//! Precompile-only strict raw Wasm admission. The runtime never parses or
//! compiles untrusted Wasm and must not depend on wasmparser.
use wasmparser::{Encoding,ExternalKind,Parser,Payload,Validator,WasmFeatures};
use std::error::Error;
pub fn validate_scalar_module(wasm:&[u8])->Result<(),Box<dyn Error>>{
 let mut memory_sections=0usize;
 let mut memories=0usize;
 let mut export_sections=0usize;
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
    let mut main_seen=false;
    let mut memory_seen=false;
    for entry in reader {
     let export=entry?;
     let seen=match (export.name,export.kind) {
      ("main",ExternalKind::Func)=>&mut main_seen,
      ("memory",ExternalKind::Memory)=>&mut memory_seen,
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
     if memory.memory64 || memory.shared || memory.page_size_log2.is_some() ||
       memory.initial>2 || memory.maximum!=Some(2){
      return Err("memory must be ordinary private wasm32 with a two-page maximum".into());
     }
     memories+=1;
    }
   }
   _=>{}
  }
 }
 if memory_sections!=1 || memories!=1{
  return Err("exactly one declared memory is required".into());
 }
 // Parser-level section filtering alone is not sufficient: otherwise a
 // type, global or function body can carry managed references or Wasm-GC
 // instructions even when it has no table, imports, or start section.
 // Use the exact same immutable snapshot that will be compiled by Wasmtime.
 validate_strict_features(wasm)
}

fn validate_strict_features(wasm:&[u8])->Result<(),Box<dyn Error>>{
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

/// Experimental check-only profile for memoryless Atto scalar guests.
/// No changes to the existing memory-bearing admission or runner.
pub fn validate_memoryless_scalar_module(wasm:&[u8])->Result<(),Box<dyn Error>>{
 use wasmparser::{Operator,ValType};
 // Bound offline check-only work before invoking native code generation.
 // These are staging limits for this profile, not general guest ABI maxima.
 const MAX_MODULE_BYTES:usize=1024*1024;
 const MAX_FUNCTIONS:u32=256;
 const MAX_TYPE_GROUPS:u32=256;
 const MAX_BODY_BYTES:usize=64*1024;
 if wasm.len()>MAX_MODULE_BYTES{return Err("memoryless module byte budget exceeded".into());}
 let mut globals=false;
 let mut exports=false;
 for payload in Parser::new(0).parse_all(wasm){
  match payload?{
   Payload::Version{encoding,..} if matches!(encoding,Encoding::Module)=>{},
   Payload::GlobalSection(reader)=>{
    if globals || reader.count()!=1{return Err("memoryless guest requires exactly one panic global".into());}
    globals=true;
    for g in reader{
     let g=g?;
     if g.ty.content_type!=ValType::I32 || !g.ty.mutable || g.ty.shared{
      return Err("memoryless panic global must be private mutable i32".into());
     }
     let mut ops=g.init_expr.get_operators_reader();
     if !matches!(ops.read()?,Operator::I32Const{value:0}) ||
        !matches!(ops.read()?,Operator::End) || !ops.eof(){
      return Err("memoryless panic global must initialize to literal zero".into());
     }
    }
   }
   Payload::ExportSection(reader)=>{
    if exports || reader.count()!=2{return Err("memoryless guest requires exactly main and panic_code exports".into());}
    exports=true;
    let (mut main,mut panic)=(false,false);
    for e in reader{
     let e=e?;
     let seen=match (e.name,e.kind,e.index){
      ("main",ExternalKind::Func,_)=>&mut main,
      ("panic_code",ExternalKind::Global,0)=>&mut panic,
      _=>return Err("unexpected memoryless export".into()),
     };
     if *seen{return Err("duplicate memoryless export".into());}
     *seen=true;
    }
    if !main || !panic{return Err("missing memoryless export".into());}
   }
   Payload::TypeSection(reader)=>{
    if reader.count()>MAX_TYPE_GROUPS{return Err("memoryless type group budget exceeded".into());}
   }
   Payload::FunctionSection(reader)=>{
    if reader.count()>MAX_FUNCTIONS{return Err("memoryless function budget exceeded".into());}
   }
   Payload::CodeSectionStart{count,..}=>{
    if count>MAX_FUNCTIONS{return Err("memoryless code body count exceeded".into());}
   }
   Payload::CodeSectionEntry(body)=>{
    if (body.range().end-body.range().start)>MAX_BODY_BYTES as u64{return Err("memoryless body byte budget exceeded".into());}
    // Local declaration groups encode potentially large counts in a few bytes.
    // Bound the expanded count, not merely the number of encoded groups.
    const MAX_LOCALS:u32=4096;
    let mut total=0u32;
    for local in body.get_locals_reader()?{
     let (count,_)=local?;
     if count>MAX_LOCALS-total{return Err("memoryless expanded locals budget exceeded".into());}
     total+=count;
    }
   }
   Payload::CustomSection(_) | Payload::End(_)=>{},
   _=>return Err("section forbidden in memoryless scalar profile".into()),
  }
 }
 if !globals || !exports{return Err("missing memoryless scalar global or exports".into());}
 validate_strict_features(wasm)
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
