use wasmtime::{Config,Engine,ExternType,Module,Mutability,ValType};
pub fn engine() -> Result<Engine,Box<dyn std::error::Error>> {
 let mut config=Config::new();
 config.consume_fuel(true);
 config.wasm_multi_memory(false);
 config.wasm_memory64(false);
 Ok(Engine::new(&config)?)
}
pub fn check_abi(m:&Module)->Result<(),Box<dyn std::error::Error>> {
 if m.imports().next().is_some(){return Err("host imports denied".into());}
 let mut entry=0usize;let mut memories=0usize;
 for ex in m.exports(){
  match (ex.name(),ex.ty()){
   ("main",ExternType::Func(f))=>{
    let mut result_types=f.results();
    if f.params().count()!=0 || !matches!(result_types.next(),Some(ValType::I64)) || result_types.next().is_some(){
     return Err("main must have exact () -> i64 signature".into());
    }entry+=1;
   }
   ("memory",ExternType::Memory(mem))=>{
    if mem.is_shared()||mem.is_64()||mem.maximum()!=Some(2)||mem.minimum()>2{
     return Err("private wasm32 memory must have bounded two-page maximum".into());
    }memories+=1;
   }
   _=>return Err("unexpected Wasm export".into())
  }
 }
 if entry!=1||memories!=1{return Err("guest must export main and memory once".into());}
 Ok(())
}

/// Fixed memory sizes, in 64 KiB pages, that `attoc` (atto-source.rs) writes:
/// 1 for strings and 16 for the object heap. Programs with neither have no memory.
pub const RUST_GUEST_PAGES:[u64;2]=[1,16];

/// Accept either `check_abi` above, unchanged, or a module from today's Rust
/// compiler. The exported `panic_code` global is what tells the two apart.
/// Returns how many pages of memory the guest may use; 0 means no memory at all.
#[allow(dead_code)] // some test crates include this file for check_abi only
pub fn admit_guest(m:&Module)->Result<u64,Box<dyn std::error::Error>> {
 if m.get_export("panic_code").is_none(){check_abi(m)?;return Ok(2);}
 if m.imports().next().is_some(){return Err("host imports denied".into());}
 let mut entry=false;let mut pages=0;
 for ex in m.exports(){
  match (ex.name(),ex.ty()){
   ("main",ExternType::Func(f))=>{
    let mut results=f.results();
    if f.params().count()!=0 || !matches!(results.next(),Some(ValType::I64)) || results.next().is_some(){
     return Err("main must have exact () -> i64 signature".into());
    }entry=true;
   }
   ("panic_code",ExternType::Global(g))=>{
    if !matches!(g.content(),ValType::I32)||g.mutability()!=Mutability::Var{
     return Err("panic_code must be a mutable i32 global".into());
    }
   }
   ("memory",ExternType::Memory(mem))=>{
    if mem.is_shared()||mem.is_64()||mem.maximum()!=Some(mem.minimum())||
      !RUST_GUEST_PAGES.contains(&mem.minimum()){
     return Err("Rust guest memory must have a fixed size of 1 or 16 pages".into());
    }pages=mem.minimum();
   }
   _=>return Err("unexpected Wasm export".into())
  }
 }
 if !entry{return Err("guest must export main once".into());}
 Ok(pages)
}


#[cfg(test)]
mod fuel_admission_tests {
 use super::engine;
 use wasmtime::Store;

 #[test]
 fn hard_fuel_is_enabled_and_isolated_per_wasmtime_store() {
  // A mutation removing consume_fuel(true) causes set_fuel to fail. This
  // protects the independent hard trap while guest 128-edge polling matures.
  let engine=engine().expect("fuel-enabled engine");
  let mut offender=Store::new(&engine,());
  let mut healthy=Store::new(&engine,());
  offender.set_fuel(128).expect("hard fuel must be enabled");
  healthy.set_fuel(512).expect("independent hard fuel");
  assert_eq!(offender.get_fuel().unwrap(),128);
  assert_eq!(healthy.get_fuel().unwrap(),512);
  offender.set_fuel(0).unwrap();
  assert_eq!(offender.get_fuel().unwrap(),0);
  assert_eq!(healthy.get_fuel().unwrap(),512,
    "one tenant's fuel exhaustion must not mutate a sibling Store");
 }
}
