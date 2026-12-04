# atto-source.wasmtime

Rust-based native Wasmtime runtime backend for AttoLang, targeting strict AOT execution, actor concurrency, tenant isolation, WASI and native WebAssembly hosting.

**Experimental / development only.** Production execution is disabled. A caller-supplied SHA-256 is not authenticated deployment authorization. Wasmtime Stores are not an OS process sandbox. WASI, full actor parity and production deployment are targets, not implemented claims.

AttoLang (formerly Oreslang / ores-lang) uses `atto` as the canonical developer CLI and `attoc` as the compiler CLI where implemented. This repository is an execution host, not a separate source compiler; use the verified compiler from [atto-source.rs](https://github.com/atto-lang/atto-source.rs). Preserve host-specific commands and historical compatibility identifiers until independently tested. Report compiler and runtime evidence separately, with exact source heads and explicit unsupported or not-executed states.

## WebAssembly architecture and repository relationships

AttoLang uses **one shared Rust compiler for WebAssembly and multiple execution hosts**, not a separate compiler for each JavaScript engine.

| Repository | Responsibility |
| --- | --- |
| [atto-source.rs](https://github.com/atto-lang/atto-source.rs) | Rust-authored AttoLang compiler: parses and checks `.atto` source and emits WebAssembly among its supported targets. The compiler itself can run natively or as Wasm (including in a browser). |
| [atto-source.wasm](https://github.com/atto-lang/atto-source.wasm) | JavaScript-hosted Wasm runtime: loads and executes compiled guests, provides worker/actor infrastructure and bridges to host-native APIs. Browser and Node.js integration exists in bounded profiles; Bun and Deno are intended host profiles, not claims of complete support. |
| [atto-source.wasmtime](https://github.com/atto-lang/atto-source.wasmtime) | Native Rust/Wasmtime execution host: runs compatible WebAssembly without a JavaScript engine, with an offline AOT precompiler and a separate compiler-free runner. Currently experimental, not production-enabled. |

```text
AttoLang (.atto)
    |
    v
atto-source.rs (shared compiler)
    |
    v
WebAssembly (.wasm) + host ABI / binding requirements
    |
    +--> atto-source.wasm
    |      Browser / Node.js / Bun / Deno host adapters
    |
    +--> atto-source.wasmtime
           Native Wasmtime / strict AOT
```

The same portable Wasm artifact can run on compatible hosts when their Wasm features, ABI, imports and capabilities match. Host-specific imports may require a different target profile or binding metadata, not a fork of the compiler. Compiler deployment (native or Wasm) is distinct from guest deployment. Existing LLVM-to-Wasm integration is another producer of compatible artifacts, not a second source compiler in the runtime repository.

### Host-native imports and portability (design target)

The following proposed AttoLang package imports describe the intended interoperability interface; they are **not a claim of implemented syntax, package availability or full API coverage**.

```atto
import bun from pkg 'bun';
import nodejs from pkg 'nodejs';
import deno from pkg 'deno';
import browser from pkg 'browser';
```

These packages should expose typed bindings to the **actual** host APIs (e.g. `Bun.serve`, `node:fs/promises`, `Deno.readFile`, browser DOM and Web APIs), not reimplement those environments in AttoLang. Package names are AttoLang namespaces, not necessarily literal JavaScript module specifiers. Bindings may use AttoLang snake_case names while forwarding to original host functions. Bun/Deno Node.js compatibility must be checked per API/version rather than assumed.

- **Compiler:** generic foreign-import resolution, type/ownership/effect checking, host-profile and capability validation, and lowering to Wasm imports/binding metadata. Unsupported or unauthorized imports must fail closed.
- **JavaScript host:** host-specific typed package declarations and adapters in atto-source.wasm (proposed `library/pkg/{browser,nodejs,bun,deno}` and `src/hosts/{browser,nodejs,bun,deno}`), native API dispatch, JS/Wasm value conversion, promises/suspension, exceptions, callbacks and foreign handle lifetimes. No separate browser/Node.js/Bun/Deno compiler repos are needed.
- **Native host:** atto-source.wasmtime implements compatible native/WASI host capabilities where supported; it does not supply JavaScript globals or JS package imports by default.
- **Portable code:** prefer portable AttoLang standard-library APIs where available. Explicit host-specific imports should be checked against the chosen host; reject incompatible combinations rather than silently emulate them.
- **Shared contracts:** coordinate the normative foreign-import, ownership and capability semantics with [atto-spec](https://github.com/atto-lang/atto-spec), target profiles with [atto-target-profiles](https://github.com/atto-lang/atto-target-profiles), and exact guest tests with [atto-platform-conformance](https://github.com/atto-lang/atto-platform-conformance) and [atto-compilers-parity-testing](https://github.com/atto-lang/atto-compilers-parity-testing). Coordinate reusable host declarations with the direct JavaScript code-generation backend [atto-source.js](https://github.com/atto-lang/atto-source.js).

Foreign imports must preserve actor isolation, ownership/lifetime constraints, permission checks, error semantics and AOT restrictions. Host-unit tests, compiler acceptance and executed guest tests are distinct evidence; roadmap statements do not establish parity or release readiness.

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

[atto-source.rs](https://github.com/atto-lang/atto-source.rs) compiles AttoLang to Wasm. [atto-source.wasm](https://github.com/atto-lang/atto-source.wasm) owns the browser and Node.js host and shared guest contracts. This repository owns the native runtime, not a second source compiler or a JavaScript API host. Native C/LLVM-generated Wasm tests do not establish source-compiled AttoLang parity.

Imported from [atto-source.wasm at fb77767f](https://github.com/atto-lang/atto-source.wasm/tree/fb77767fea8f84911b6cd051d7131010d86d9782/aot-host). Original code is retained pending verification and coordinated cutover. No passing new-repo build is implied. Follow [organization agent policy](https://github.com/atto-lang/.github/blob/main/AGENTS.md).
