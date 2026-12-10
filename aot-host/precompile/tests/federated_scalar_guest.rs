// Test-only Wasmtime execution of locally compiled synthetic Atto guests.
// Does not change production AOT admission or enable caller-controlled pins.
use std::{env, fs, path::PathBuf};
use wasmtime::{Engine, Instance, Module, Store};
#[test]
#[ignore = "requires pinned compiler-produced fixture files; dedicated CI invokes explicitly"]
fn executes_federated_scalar_guests() {
    let root = PathBuf::from(env::var_os("FEDERATED_WASM_DIR").expect("required compiled guests"));
    let engine = Engine::default();
    let cases = [("weighted",-4_i64),("reordered",-4),("upper",1572816),("lower",-1572816),("denominator",6)];
    for (name, expected) in cases {
        let bytes = fs::read(root.join(format!("{name}.wasm"))).expect("missing compiler artifact");
        let module = Module::new(&engine, &bytes).expect("valid compiled Wasm");
        assert_eq!(module.imports().count(), 0);
        let mut store = Store::new(&engine, ());
        let instance = Instance::new(&mut store, &module, &[]).expect("instantiate");
        let main = instance.get_typed_func::<(), i64>(&mut store, "main").expect("i64 entry");
        assert_eq!(main.call(&mut store, ()).expect("execute"), expected, "{name}");
        println!("FEDERATED_WASMTIME_CASE_OK|{name}|{expected}");
    }
}
