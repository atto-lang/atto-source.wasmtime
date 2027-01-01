//! Precompile-only strict raw Wasm admission. The runtime never parses or
//! compiles untrusted Wasm and must not depend on wasmparser.
use wasmparser::{Encoding,ExternalKind,MemoryType,Parser,Payload,Validator,WasmFeatures};
use crate::profile::RUST_GUEST_PAGES;
use std::error::Error;
pub fn validate_scalar_module(wasm:&[u8])->Result<(),Box<dyn Error>>{
 let mut memory_sections=0usize;
 let mut declared:Option<MemoryType>=None;
 let mut export_sections=0usize;
 let mut main_seen=false;
 let mut memory_seen=false;
 let mut panic_seen=false;
 for payload in Parser::new(0).parse_all(wasm){
  match payload?{
   Payload::Version{encoding,..}=>{
    if !matches!(encoding,Encoding::Module){
     return Err("components are not admitted in scalar profile".into());
    }
   }
   Payload::ImportSection(_)=>return Err("guest imports are forbidden".into()),
   // Restrict export names and kinds before any Wasmtime compilation.
   // Signature, index and completeness checks remain in the compiled ABI gate.
   Payload::ExportSection(reader)=>{
    export_sections+=1;
    if export_sections!=1{return Err("duplicate Wasm export section".into());}
    for entry in reader {
     let export=entry?;
     let seen=match (export.name,export.kind) {
      ("main",ExternalKind::Func)=>&mut main_seen,
      ("memory",ExternalKind::Memory)=>&mut memory_seen,
      ("panic_code",ExternalKind::Global)=>&mut panic_seen,
      _=>return Err("unexpected or mis-typed Wasm export".into()),
     };
     if *seen {
      return Err("duplicate Wasm export identity".into());
     }
     *seen=true;
    }
   }
   Payload::StartSection{..}=>return Err("guest start sections are forbidden".into()),
   Payload::TableSection(_)=>return Err("guest tables are forbidden".into()),
   Payload::ElementSection(_)=>return Err("guest element sections are forbidden".into()),
   Payload::TagSection(_)=>return Err("guest tags are forbidden".into()),
   Payload::UnknownSection{..}=>return Err("unknown Wasm sections are forbidden".into()),
   Payload::MemorySection(reader)=>{
    memory_sections+=1;
    if memory_sections!=1 || reader.count()!=1{
     return Err("exactly one private declared memory is required".into());
    }
    for parsed in reader{
     let memory=parsed?;
     if memory.memory64 || memory.shared || memory.page_size_log2.is_some(){
      return Err("memory must be ordinary private wasm32".into());
     }
     declared=Some(memory);
    }
   }
   _=>{}
  }
 }
 // Size limits wait until the exports are known: only a module that exports
 // panic_code, as today's Rust compiler does, gets the second set of limits.
 match declared {
  Some(memory) if !panic_seen=>if memory.initial>2 || memory.maximum!=Some(2){
   return Err("memory must be ordinary private wasm32 with a two-page maximum".into());
  },
  None if !panic_seen=>return Err("exactly one declared memory is required".into()),
  Some(memory)=>{
   if !memory_seen{return Err("declared memory must be exported".into());}
   if memory.maximum!=Some(memory.initial) || !RUST_GUEST_PAGES.contains(&memory.initial){
    return Err("Rust guest memory must have a fixed size of 1 or 16 pages".into());
   }
  }
  None=>{}
 }
 // Parser-level section filtering alone is not sufficient: otherwise a
 // type, global or function body can carry managed references or Wasm-GC
 // instructions even when it has no table, imports, or start section.
 // Use the exact same immutable snapshot that will be compiled by Wasmtime.
 let mut features=WasmFeatures::default();
 features.remove(
  WasmFeatures::GC |
  WasmFeatures::GC_TYPES |
  WasmFeatures::REFERENCE_TYPES |
  WasmFeatures::FUNCTION_REFERENCES |
  WasmFeatures::SIMD |
  WasmFeatures::RELAXED_SIMD |
  WasmFeatures::TAIL_CALL |
  WasmFeatures::THREADS |
  WasmFeatures::EXCEPTIONS |
  WasmFeatures::MEMORY64 |
  WasmFeatures::MULTI_MEMORY
 );
 Validator::new_with_features(features).validate_all(wasm)?;
 Ok(())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn invalid_module_and_no_memory_fail_closed(){
  assert!(validate_scalar_module(&[0,97,115,109,1,0,0,0]).is_err());
  assert!(validate_scalar_module(&[1,2,3]).is_err());
 }
 #[test]
 fn reject_start_table_and_hidden_memory(){
  // One otherwise well-formed (but empty) Wasm memory section declares a
  // private 1..2 memory; type/code/function sections are not needed for this
  // raw admission precheck.
  let memory=&[0,97,115,109,1,0,0,0,5,4,1,1,1,2][..];
  assert!(validate_scalar_module(memory).is_ok());
  let mut with_table=memory.to_vec();
  // A table section even with zero entries is unsupported.
  with_table.extend_from_slice(&[4,1,0]);
  assert!(validate_scalar_module(&with_table).is_err());
  let mut with_start=memory.to_vec();
  with_start.extend_from_slice(&[8,1,0]);
  assert!(validate_scalar_module(&with_start).is_err());
  // A memory-section with 2 memories is rejected before executable codegen.
  let two=[0,97,115,109,1,0,0,0,5,7,2,1,1,2,1,1,2];
  assert!(validate_scalar_module(&two).is_err());
 }

 #[test]
 fn strict_aot_rejects_valid_externref_function_types(){
  // A valid core module carrying an otherwise unused externref parameter.
  // Default wasmparser validation allows it; the sealed zero-GC profile does not.
  let wasm=[
   0,97,115,109,1,0,0,0,
   1,5,1,0x60,1,0x6f,0,
   5,4,1,1,1,2,
  ];
  assert!(Validator::new().validate_all(&wasm).is_ok());
  assert!(validate_scalar_module(&wasm).is_err());
 }
 #[test]
 fn strict_aot_rejects_valid_gc_struct_types(){
  // One unused empty struct definition (GC type opcode 0x5f), plus
  // otherwise allowed fixed private wasm32 memory.
  let wasm=[
   0,97,115,109,1,0,0,0,
   1,3,1,0x5f,0,
   5,4,1,1,1,2,
  ];
  assert!(Validator::new().validate_all(&wasm).is_ok());
  assert!(validate_scalar_module(&wasm).is_err());
 }
 #[test]
 fn strict_aot_rejects_reference_instruction_even_without_exports(){
  // Valid function: ref.null extern; drop; end. There is no table or
  // externref export; scanning sections by kind would miss the operation.
  let wasm=[
   0,97,115,109,1,0,0,0,
   1,4,1,0x60,0,0,
   3,2,1,0,
   5,4,1,1,1,2,
   10,7,1,5,0,0xd0,0x6f,0x1a,0x0b,
  ];
  assert!(Validator::new().validate_all(&wasm).is_ok());
  assert!(validate_scalar_module(&wasm).is_err());
 }


 #[test]
 fn strict_scalar_profile_rejects_valid_simd_function_body(){
  // Valid zero-import module with private memory and unused v128.const.
  // SIMD code never belongs in core-wasm.i64-v1 without a new profile.
  let mut wasm=vec![
   0,97,115,109,1,0,0,0,
   1,5,1,0x60,0,1,0x7e,
   3,2,1,0,
   5,4,1,1,1,2,
   7,17,2,4,109,97,105,110,0,0,6,109,101,109,111,114,121,2,0,
   10,25,1,23,0,0xfd,0x0c
  ];
  wasm.extend_from_slice(&[0;16]); // v128.const immediate
  wasm.extend_from_slice(&[0x1a,0x42,42,0x0b]); // drop; i64.const 42; end
  assert!(Validator::new().validate_all(&wasm).is_ok());
  assert!(validate_scalar_module(&wasm).is_err());
 }
 #[test]
 fn strict_scalar_profile_accepts_ordinary_static_call_body(){
  // Ordinary direct calls must survive the scalar feature mask.
  let wasm=[
   0,97,115,109,1,0,0,0,
   1,5,1,0x60,0,1,0x7e,
   3,3,2,0,0,
   5,4,1,1,1,2,
   7,17,2,4,109,97,105,110,0,0,6,109,101,109,111,114,121,2,0,
   10,11,2,4,0,0x10,1,0x0b,4,0,0x42,42,0x0b
  ];
  assert!(Validator::new().validate_all(&wasm).is_ok());
  assert!(validate_scalar_module(&wasm).is_ok());
 }

 #[test]
 fn strict_scalar_profile_rejects_valid_tail_call_body(){
  // Valid main() returning 42 via return_call helper(). Node scalar
  // admission rejects opcode 0x12; strict native precompile must agree.
  let wasm=[
   0,97,115,109,1,0,0,0,
   1,5,1,0x60,0,1,0x7e,
   3,3,2,0,0,
   5,4,1,1,1,2,
   7,17,2,4,109,97,105,110,0,0,6,109,101,109,111,114,121,2,0,
   10,11,2,4,0,0x12,1,0x0b,4,0,0x42,42,0x0b
  ];
  assert!(Validator::new().validate_all(&wasm).is_ok());
  assert!(validate_scalar_module(&wasm).is_err());
 }

 #[test]
 fn actor_host_import_must_be_rejected_not_reinterpreted_as_scalar(){
  // Imported functions must be rejected before Wasmtime scalar native codegen.
  let imported=[0,97,115,109,1,0,0,0,
                2,9,1,3,101,110,118,1,102,0,0];
  assert!(validate_scalar_module(&imported).is_err());
 }
}


#[cfg(test)]
mod export_preflight_tests {
 use super::validate_scalar_module;

 // These synthetic binaries exercise only the byte-level precompile filter.
 // They do not prove that Wasmtime will compile or execute an actual guest.
 fn raw_module(exports:&[(&str,u8)]) -> Vec<u8> {
  let mut wasm=vec![0,97,115,109,1,0,0,0];
  // One () -> () type and one function so that function index zero exists:
  // admission now also runs the full wasmparser Validator, which rejects
  // exports of undeclared indices.
  wasm.extend_from_slice(&[1,4,1,0x60,0,0]); // type section
  wasm.extend_from_slice(&[3,2,1,0]);        // function section
  // Private wasm32 memory with minimum one, maximum two pages.
  wasm.extend_from_slice(&[5,4,1,1,1,2]);
  let mut payload=vec![exports.len() as u8];
  for &(name,kind) in exports {
   assert!(name.len()<128);
   payload.push(name.len() as u8);
   payload.extend_from_slice(name.as_bytes());
   payload.push(kind);
   payload.push(0); // index zero; index validation belongs to Wasmtime.
  }
  assert!(payload.len()<128);
  wasm.push(7); // export section
  wasm.push(payload.len() as u8);
  wasm.extend(payload);
  wasm.extend_from_slice(&[10,4,1,2,0,0x0b]); // code section: empty body
  wasm
 }

 #[test]
 fn permits_only_expected_public_names_and_kinds_in_preflight() {
  let allowed=raw_module(&[("main",0),("memory",2)]);
  assert!(validate_scalar_module(&allowed).is_ok());
  for exports in [
   vec![("debug",0),("memory",2)],
   vec![("main",0),("memory",2),("leak",2)],
   vec![("main",2),("memory",2)],
   vec![("main",0),("memory",0)],
   vec![("main",0),("memory",3)],
  ] {
   let error=validate_scalar_module(&raw_module(&exports)).unwrap_err();
   assert!(error.to_string().contains("unexpected or mis-typed Wasm export"),
    "wrong denial for {exports:?}: {error}");
  }
 }

 #[test]
 fn duplicate_export_names_are_rejected_before_compilation() {
  for exports in [
   vec![("main",0),("main",0),("memory",2)],
   vec![("main",0),("memory",2),("memory",2)],
  ] {
   let error=validate_scalar_module(&raw_module(&exports)).unwrap_err();
   assert!(error.to_string().contains("duplicate Wasm export identity"),
    "wrong duplicate-denial cause: {error}");
  }
 }

 #[test]
 fn repeated_export_sections_cannot_reset_export_identity_tracking() {
  let mut raw=raw_module(&[("main",0),("memory",2)]);
  // Another empty export section is invalid even without a duplicate name.
  raw.extend_from_slice(&[7,1,0]);
  assert!(validate_scalar_module(&raw).is_err());
 }

 #[test]
 fn no_exports_does_not_impersonate_executable_guest_evidence() {
  // Raw structural admission is not the post-compilation profile::check_abi
  // check: missing exports must still fail the final compiled ABI gate.
  assert!(validate_scalar_module(&raw_module(&[])).is_ok());
 }
}

// Modules shaped like the output of today's Rust compiler, and close variants.
#[cfg(test)]
mod rust_guest_tests {
 use super::validate_scalar_module;
 use crate::profile;
 use wasmtime::Module;

 fn section(out:&mut Vec<u8>,id:u8,body:&[u8]) {
  assert!(body.len()<128);
  out.extend_from_slice(&[id,body.len() as u8]);
  out.extend_from_slice(body);
 }
 /// main returns 42. `memory` is the body of the memory section, `global` is
 /// the type and mutability of global 0, `exports` are (name, kind), index 0.
 fn guest(memory:&[u8],global:[u8;2],exports:&[(&str,u8)])->Vec<u8> {
  let mut wasm=vec![0,97,115,109,1,0,0,0];
  section(&mut wasm,1,&[1,0x60,0,1,0x7e]);
  section(&mut wasm,3,&[1,0]);
  if !memory.is_empty(){section(&mut wasm,5,memory);}
  let zero=if global[0]==0x7e{0x42}else{0x41};
  section(&mut wasm,6,&[1,global[0],global[1],zero,0,0x0b]);
  let mut body=vec![exports.len() as u8];
  for (name,kind) in exports {
   body.push(name.len() as u8);
   body.extend_from_slice(name.as_bytes());
   body.extend_from_slice(&[*kind,0]);
  }
  section(&mut wasm,7,&body);
  section(&mut wasm,10,&[1,4,0,0x42,42,0x0b]);
  wasm
 }
 const I32_VAR:[u8;2]=[0x7f,1];
 const MAIN:(&str,u8)=("main",0);
 const MEMORY:(&str,u8)=("memory",2);
 const PANIC:(&str,u8)=("panic_code",3);

 /// The pages the compiled-module check grants, after the byte-level check.
 fn admit(wasm:&[u8])->Result<u64,String> {
  validate_scalar_module(wasm).map_err(|e|e.to_string())?;
  let module=Module::from_binary(&profile::engine().unwrap(),wasm).unwrap();
  profile::admit_guest(&module).map_err(|e|e.to_string())
 }

 #[test]
 fn accepts_the_three_shapes_the_rust_compiler_writes() {
  assert_eq!(admit(&guest(&[],I32_VAR,&[MAIN,PANIC])),Ok(0));
  assert_eq!(admit(&guest(&[1,1,1,1],I32_VAR,&[MAIN,PANIC,MEMORY])),Ok(1));
  assert_eq!(admit(&guest(&[1,1,16,16],I32_VAR,&[MAIN,PANIC,MEMORY])),Ok(16));
 }
 #[test]
 fn modules_without_panic_code_keep_the_two_page_rule() {
  assert_eq!(admit(&guest(&[1,1,1,2],I32_VAR,&[MAIN,MEMORY])),Ok(2));
  for memory in [&[][..],&[1,1,1,1],&[1,1,16,16]] {
   let exports=if memory.is_empty(){vec![MAIN]}else{vec![MAIN,MEMORY]};
   assert!(admit(&guest(memory,I32_VAR,&exports)).is_err(),"{memory:?}");
  }
 }
 #[test]
 fn rejects_every_other_rust_guest_memory() {
  // Growable, unbounded, larger, empty, and sizes the compiler never writes.
  for memory in [&[1,1,1,2][..],&[1,1,1,16],&[1,0,16],&[1,1,17,17],&[1,1,0,0],&[1,1,2,2]] {
   assert_eq!(admit(&guest(memory,I32_VAR,&[MAIN,PANIC,MEMORY])).unwrap_err(),
    "Rust guest memory must have a fixed size of 1 or 16 pages","{memory:?}");
  }
  assert_eq!(admit(&guest(&[1,1,16,16],I32_VAR,&[MAIN,PANIC])).unwrap_err(),
   "declared memory must be exported");
 }
 #[test]
 fn rejects_a_panic_code_of_another_type_or_kind() {
  for global in [[0x7f,0],[0x7e,1]] { // constant i32, mutable i64
   assert_eq!(admit(&guest(&[],global,&[MAIN,PANIC])).unwrap_err(),
    "panic_code must be a mutable i32 global");
  }
  assert!(admit(&guest(&[],I32_VAR,&[MAIN,("panic_code",0)])).is_err());
 }
 #[test]
 fn panic_code_does_not_open_any_other_export() {
  for exports in [vec![MAIN,PANIC,("heap",3)],vec![MAIN,PANIC,("actor_init",0)],
    vec![MAIN,PANIC,PANIC],vec![PANIC]] {
   assert!(admit(&guest(&[],I32_VAR,&exports)).is_err(),"{exports:?}");
  }
 }
 #[test]
 fn tenants_still_accept_only_the_two_page_guest() {
  let engine=profile::engine().unwrap();
  let check=|wasm:Vec<u8>|profile::check_abi(&Module::from_binary(&engine,&wasm).unwrap());
  assert!(check(guest(&[1,1,1,2],I32_VAR,&[MAIN,MEMORY])).is_ok());
  assert!(check(guest(&[1,1,16,16],I32_VAR,&[MAIN,PANIC,MEMORY])).is_err());
  assert!(check(guest(&[],I32_VAR,&[MAIN,PANIC])).is_err());
 }
}

#[test]
fn rejects_native_session_imports_before_codegen() {
    // Ordinary valid Wasm with a bounded memory and a () -> i64 main.
    // Keep import denial independent of malformed bytes or export errors.
    let header = [0,97,115,109,1,0,0,0,1,5,1,0x60,0,1,0x7e];
    for module in ["", "native:archive_store", "archive_store", "env"] {
        let mut wasm = header.to_vec();
        if !module.is_empty() {
            let name = "session_blocking";
            let mut imports = vec![1, module.len() as u8];
            imports.extend_from_slice(module.as_bytes());
            imports.push(name.len() as u8);
            imports.extend_from_slice(name.as_bytes());
            imports.extend_from_slice(&[0,0]);
            wasm.extend_from_slice(&[2, imports.len() as u8]);
            wasm.extend(imports);
        }
        let main = u8::from(!module.is_empty());
        wasm.extend_from_slice(&[
            3,2,1,0, 5,4,1,1,1,2,
            7,17,2,4,b'm',b'a',b'i',b'n',0,main,
            6,b'm',b'e',b'm',b'o',b'r',b'y',2,0,
            10,6,1,4,0,0x42,42,0x0b,
        ]);
        Validator::new().validate_all(&wasm).unwrap();
        let result = validate_scalar_module(&wasm);
        if module.is_empty() {
            result.unwrap();
        } else {
            assert_eq!(result.unwrap_err().to_string(), "guest imports are forbidden");
        }
    }
}
