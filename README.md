# atto-source.wasmtime

Rust-based native Wasmtime runtime backend for AttoLang, targeting strict AOT execution, actor concurrency, tenant isolation, WASI and native WebAssembly hosting.

**Experimental / development only.** Production execution is disabled. A caller-supplied SHA-256 is not authenticated deployment authorization. Wasmtime Stores are not an OS process sandbox. WASI, full actor parity and production deployment are targets, not implemented claims.

## Layout

- [aot-host/precompile](aot-host/precompile): trusted offline precompiler, Wasmtime with Cranelift.
- [aot-host/run](aot-host/run): independent compiler-free native runner, tenant Stores, fuel and lifecycle.
- [aot-host/tests](aot-host/tests): executable Wasm smoke and negative cases.
- [spikes/tenant-vm-wasmtime](spikes/tenant-vm-wasmtime): experimental tenant prototype.
- [docs](docs): design and historical source-repository evidence, not a new test receipt.
- [ci/import-provenance.json](ci/import-provenance.json): original Git blob IDs and source head.

On Linux with Rust 1.96.0, Node 22, Clang and LLD:

```sh
cargo test --locked --manifest-path aot-host/precompile/Cargo.toml
cargo test --locked --manifest-path aot-host/run/Cargo.toml
node --test tests/*.test.mjs
bash aot-host/tests/smoke.sh
```

Keep the Cargo builds independent; workspace feature unification must not add runtime compilation to the runner. See [security and usage notes](aot-host/README.md).

[atto-source.rs](https://github.com/atto-lang/atto-source.rs) compiles AttoLang to Wasm. [atto-source.wasm](https://github.com/atto-lang/atto-source.wasm) owns the browser and Node.js host and shared guest contracts. This repository owns the native runtime, not a second source compiler. Native C/LLVM-generated Wasm tests do not establish source-compiled AttoLang parity.

Imported from [atto-source.wasm at fb77767f](https://github.com/atto-lang/atto-source.wasm/tree/fb77767fea8f84911b6cd051d7131010d86d9782/aot-host). Original code is retained pending verification and coordinated cutover. No passing new-repo build is implied. Follow [organization agent policy](https://github.com/atto-lang/.github/blob/main/AGENTS.md).
