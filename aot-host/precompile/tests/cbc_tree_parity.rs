//! Development-only engine comparison. Does not exercise the compiler-free
//! production runner or authenticate externally supplied native artifacts.
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use wasmtime::{Config, Engine, Instance, Module, Store};

#[test]
#[ignore = "requires locally compiled CBC_TEST_WASM fixture"]
fn cbc_tree_parity() {
    let path = std::env::var_os("CBC_TEST_WASM").expect("CBC_TEST_WASM required");
    let bytes = std::fs::read(path).expect("read locally compiled test guest");
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).expect("engine");
    let module = Module::new(&engine, &bytes).expect("compile test module");
    assert_eq!(module.imports().count(), 0);
    let mut store = Store::new(&engine, ());
    store.set_fuel(1_000_000).expect("fuel");
    let instance = Instance::new(&mut store, &module, &[]).expect("instantiate");
    let boundary = instance.get_typed_func::<(), i32>(&mut store, "boundary").expect("boundary");
    let run = instance.get_typed_func::<i32, i32>(&mut store, "run").expect("run");
    let cell = instance.get_typed_func::<(i32,i32), i32>(&mut store, "cell").expect("cell");
    assert_eq!(boundary.call(&mut store, ()).expect("terminal boundary"), 1);
    let mut charge = Sha256::new();
    let mut full = Sha256::new();
    let (mut accepted, mut denied, mut stale) = (0,0,0);
    for h in 0..104_976 {
        store.set_fuel(1_000_000).expect("per-history fuel");
        stale += run.call(&mut store, h).expect("history");
        let mut a = h.to_string();
        let mut b = a.clone();
        for k in 0..4 {
            let mut row = [0i32;21];
            for (j,v) in row.iter_mut().enumerate() {
                *v = cell.call(&mut store, (k,j as i32)).expect("trace cell");
            }
            match row[0] { 0 => denied += 1, 1 => accepted += 1, _ => panic!("invalid decision") }
            a.push('\t'); b.push('\t');
            for (j,v) in row.iter().enumerate() {
                if j != 0 { b.push(','); if j < 13 { a.push(','); } }
                write!(&mut b,"{v}").expect("format full");
                if j < 13 { write!(&mut a,"{v}").expect("format charge"); }
            }
        }
        a.push('\n'); b.push('\n');
        charge.update(a.as_bytes()); full.update(b.as_bytes());
    }
    assert_eq!((accepted,denied,stale),(133524,286380,2320));
    assert_eq!(format!("{:x}",charge.finalize()),"15b567505ebbe820d9af35bdb71ec495b41fd3f7c45cf8ed00f1bb846fbca913");
    assert_eq!(format!("{:x}",full.finalize()),"81b5a328d023c514e205324652befbb008b3ed38394a93f2808b78b61bc81056");
    println!("CBC_WASMTIME_HOST_PASS histories=104976 decisions=419904 accepted={accepted} denied={denied} stale={stale}");
}
