// Test-only safe Wasmtime execution of locally produced, reviewed scalar modules.
// No serialized native input or unsafe deserialization; no release loader change.
#[path = "../../profile.rs"] mod profile;
#[path = "../src/wasm_admission.rs"] mod wasm_admission;
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path};
use wasmtime::{Instance, Module, Store};

const POSITIVE: [&str; 9] = [
    "line-comment-lf", "line-comment-cr", "line-comment-crlf",
    "nested-block-lf", "nested-block-cr", "nested-block-crlf",
    "trailing-line-lf", "trailing-line-cr", "trailing-line-crlf",
];

#[test]
#[ignore = "requires independently reviewed local producer artifacts and source receipts"]
fn shared_line_ending_host_executes_reviewed_modules() {
    let root = env::var("ATTO_REVIEWED_LINE_ENDING_DIR").expect("reviewed producer directory required");
    let root = Path::new(&root);
    let engine = profile::engine().expect("host engine");
    for id in POSITIVE {
        let path = root.join(format!("{id}.wasm"));
        let meta = fs::symlink_metadata(&path).expect("local module");
        assert!(meta.is_file() && meta.len() > 8 && meta.len() <= 16 * 1024 * 1024);
        let bytes = fs::read(&path).expect("module bytes");
        assert_eq!(bytes.len() as u64, meta.len());
        let expected = fs::read_to_string(root.join(format!("{id}.sha256"))).expect("reviewed digest");
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), expected.trim(), "{id}");
        wasm_admission::validate_scalar_module(&bytes).expect("strict scalar admission");
        let module = Module::from_binary(&engine, &bytes).expect("trusted build-side translation");
        profile::check_abi(&module).expect("strict ABI");
        let mut store = Store::new(&engine, ());
        store.set_fuel(1_000_000).expect("fuel");
        let instance = Instance::new(&mut store, &module, &[]).expect("no imports");
        let main = instance.get_typed_func::<(), i64>(&mut store, "main").expect("main");
        assert_eq!(main.call(&mut store, ()).expect("guest completion"), 42, "{id}");
        println!("WASMTIME_LINE_ENDING_HOST id={id} result=42");
    }
}
