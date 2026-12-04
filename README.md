# atto-source.wasmtime

Native Rust/Wasmtime runtime backend for AttoLang, targeting strict ahead-of-time (AOT) execution, actor concurrency, tenant isolation, WASI and native WebAssembly hosting.

**Status: experimental, development only.** Production execution remains disabled. A caller-provided hash is not authenticated deployment authorization. Wasmtime Stores are not an OS process sandbox.

## Repository boundaries

- [atto-source.rs](https://github.com/atto-lang/atto-source.rs): AttoLang source compiler.
- [atto-source.wasm](https://github.com/atto-lang/atto-source.wasm): browser and Node.js host runtime, shared guest ABI integration.
- This repository: native Wasmtime precompilation, compiler-free AOT execution and tenant runtime experiments. No independent AttoLang compiler.

The initial import is sourced from [atto-source.wasm at fb77767f](https://github.com/atto-lang/atto-source.wasm/tree/fb77767fea8f84911b6cd051d7131010d86d9782/aot-host). The original remains in place until independently verified migration and follow-up integration.

See [organization agent policy](https://github.com/atto-lang/.github/blob/main/AGENTS.md). No release or production approval is implied by this bootstrap.
