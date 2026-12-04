//! Test-only native execution of the checked-in, independently generated
//! portable fixtures. No serialization, deserialization or runner admission.
use std::{fs,path::PathBuf};
use wasmtime::{Instance,Module,Store,StoreLimitsBuilder,Trap,Val};

#[derive(Debug,PartialEq,Eq)]
enum Outcome { Result(i64), Overflow, FuelExhausted, Invalid }

fn observe(module:&Module,engine:&wasmtime::Engine,fuel:u64)->Outcome{
    let limits=StoreLimitsBuilder::new().memories(0).tables(0).instances(1).memory_size(0).build();
    let mut store=Store::new(engine,limits);
    store.limiter(|limits|limits);
    store.set_fuel(100_000).expect("fuel-enabled test engine");
    let instance=Instance::new(&mut store,module,&[]).expect("validated fixture instance");
    let panic=instance.get_global(&mut store,"panic_code").expect("panic global");
    assert!(matches!(panic.get(&mut store),Val::I32(0)));
    let main=instance.get_typed_func::<(),i64>(&mut store,"main").expect("fixture main signature");
    store.set_fuel(fuel).expect("bounded fixture call fuel");
    let result=main.call(&mut store,());
    let code=panic.get(&mut store);
    match (result,code){
        (Ok(value),Val::I32(0))=>Outcome::Result(value),
        (Err(error),Val::I32(1)) if matches!(error.downcast_ref::<Trap>(),Some(Trap::UnreachableCodeReached))=>Outcome::Overflow,
        (Err(error),_) if matches!(error.downcast_ref::<Trap>(),Some(Trap::OutOfFuel))=>Outcome::FuelExhausted,
        _=>Outcome::Invalid,
    }
}

#[test]
#[ignore = "explicit CI fixture gate; requires Node-generated fixture directory"]
fn native_memoryless_outcomes(){
    let dir=PathBuf::from(std::env::var_os("ATTO_MEMORYLESS_FIXTURES").expect("fixture directory required"));
    let engine=super::profile::engine().expect("test engine");
    for (name,expected) in [
        ("normal",Outcome::Result(42)),("overflow",Outcome::Overflow),
        ("uncoded",Outcome::Invalid),("wrong_code",Outcome::Invalid),("stale_code",Outcome::Invalid),
    ]{
        let bytes=fs::read(dir.join(format!("{name}.wasm"))).expect("fixture bytes");
        super::wasm_admission::validate_memoryless_scalar_module(&bytes).expect("strict raw fixture admission");
        let module=Module::from_binary(&engine,&bytes).expect("compile fixture");
        assert_eq!(observe(&module,&engine,100_000),expected,"{name}");
        // A fresh Store must not inherit panic state or spent fuel.
        assert_eq!(observe(&module,&engine,100_000),expected,"fresh {name}");
        // Exhaustion is distinct from a language overflow receipt.
        assert_eq!(observe(&module,&engine,0),Outcome::FuelExhausted,"zero fuel {name}");
    }
    println!("MEMORYLESS_NATIVE_FIXTURES=15");
}

#[test]
#[ignore = "explicit pinned Atto compiler fixture gate; requires generated artifacts"]
fn native_atto_source_outcomes(){
    let dir=PathBuf::from(std::env::var_os("ATTO_SOURCE_FIXTURES").expect("fixture directory required"));
    let producer=std::env::var("ATTO_SOURCE_PRODUCER").expect("exact producer head required");
    let artifacts=super::source_parity_receipt::verified_wasm(&dir,&producer).expect("exact source parity receipt");
    let engine=super::profile::engine().expect("test engine");
    for (name,expected) in [
        ("scalar_direct",Outcome::Result(42)),
        ("scalar_wrappers",Outcome::Result(69)),
        ("scalar_signed",Outcome::Result(-42)),
        ("scalar_overflow",Outcome::Overflow),
    ]{
        let (_,bytes)=artifacts.iter().find(|(n,_)|*n==name).expect("verified case");
        super::wasm_admission::validate_memoryless_scalar_module(bytes).expect("strict source artifact admission");
        let module=Module::from_binary(&engine,bytes).expect("compile source-generated fixture");
        assert_eq!(observe(&module,&engine,100_000),expected,"{name}");
        assert_eq!(observe(&module,&engine,100_000),expected,"fresh {name}");
    }
    println!("ATTO_SOURCE_NATIVE_WASMTIME=8");
}
