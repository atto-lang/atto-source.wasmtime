# atto-source.wasmtime

## Guest execution requirements

[Atto execution policy](https://github.com/atto-lang/atto-spec/pull/951) requires **full guest AOT** even during development and debugging. OresVM dispatches compiled entries. No Atto interpreter, first-use compilation or fallback is permitted. Reject unsupported paths before emitting executable code.

JIT may only optimize existing compiled paths or instrument authorized side effects such as logs and traces. Sealed images forbid both forms of JIT. Test the same artifact with JIT disabled first. Compare results, errors, application effects and cleanup after enabling and removing optional probes. Qualify guest and process zero-GC separately.

**Dependency linkage and call dispatch are independent.** Static linkage includes a dependency in the image. Dynamic linkage binds an authenticated, ABI-compatible precompiled module before its initializers run. Either can use a fixed call target or select among admitted compiled targets at runtime. For example, a shared library can export one fixed function, and a static executable can use a vtable. Mixed linkage chooses per dependency. Sealed builds require static guest linkage but still permit closed dynamic dispatch. Neither choice authorizes runtime compilation or live rebinding. Only actors may upgrade under the separate generation protocol. See [package linkage](https://github.com/atto-lang/atto-spec/blob/main/language/package-linkage-profiles-v1.md).

Keep Cranelift in the offline builder. The compiler-free runner must refuse raw Wasm requiring compilation, incompatible images and missing imports before activation. A Store or a precompiled host alone cannot prove guest AOT.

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

## AI implementation handoff (proposed rollout)

This roadmap is a target, not evidence of implemented features. Before coding, read organization and repository AGENTS.md, inspect the current main tree, open PRs and issues, and reconcile this plan with current normative specifications. Reuse existing implementations rather than duplicating them. Mark each milestone PLANNED, PARTIAL, IMPLEMENTED or VERIFIED with links and exact evidence; initial status is unassessed unless stated above.

### Phase 1

- [ ] Reproduce independent precompiler/runner builds and existing smoke/negative tests; inventory imported provenance and supported Wasm ABI.
- [ ] Add positive, negative and regression fixtures; record reproducible commands and exact-head results before advancing.

### Phase 2

- [ ] Seal offline AOT artifact manifest with authenticated authorization, target/engine compatibility, digest verification and safe deserialization trust boundary.
- [ ] Add positive, negative and regression fixtures; record reproducible commands and exact-head results before advancing.

### Phase 3

- [ ] Enforce compiler-free runner linkage, deny-by-default imports, fuel/memory/table limits and deterministic tenant cleanup; test hostile artifacts.
- [ ] Add positive, negative and regression fixtures; record reproducible commands and exact-head results before advancing.

### Phase 4

- [ ] Implement actor mailbox, scheduling, cancellation, backpressure and isolation contracts with bounded model checks and runtime negative controls.
- [ ] Add positive, negative and regression fixtures; record reproducible commands and exact-head results before advancing.

### Phase 5

- [ ] Add capability-scoped WASI and native bindings, separate process sandbox where required, and explicit unsupported JS imports.
- [ ] Add positive, negative and regression fixtures; record reproducible commands and exact-head results before advancing.

### Phase 6

- [ ] Run source-compiled Atto guests against JS and native hosts, verify parity, AOT and zero-GC claims separately; keep production disabled until security and release gates pass.
- [ ] Add positive, negative and regression fixtures; record reproducible commands and exact-head results before advancing.

## Delivery and acceptance gates

- Create a scoped draft PR for each work package with dependencies, changes, tests, evidence and blockers. Resolve conflicts semantically; stack dependent changes in order and requalify changed trees.
- Keep canonical semantics in [atto-spec](https://github.com/atto-lang/atto-spec); coordinate [compiler parity](https://github.com/atto-lang/atto-compilers-parity-testing) and [platform conformance](https://github.com/atto-lang/atto-platform-conformance). Track unsupported features explicitly across Java, Rust, LLVM, Forge, .NET, Cranelift, Wasm, JS and Wasmtime where applicable.
- Record exact source/head/tree SHA, toolchain, commands, executed steps, fixture counts, negative controls, artifact digests and receipt URLs. Zero-step/no-runner CI is NOT_EXECUTED. Never infer success from a green empty job. Use an authorized mirror only under source-export policy, without secrets or cross-org checkout.
- Separate unit tests, guest execution, bounded model checking, solver results and machine-checked proofs. Document assumptions and bounds; UNKNOWN is not PASS.
- Preserve actor isolation, cancellation cleanup, deterministic ownership and strict AOT/zero-GC targets where applicable. Reject unsupported paths rather than silently falling back.
- At handoff, update this roadmap with completed phase, remaining tasks, exact PRs/SHAs, reproducible evidence and the next smallest independently testable task. Do not mark a feature complete merely because a PR exists.

<!-- shared-stdlib:begin -->
## Shared core, alloc and std source

Portable library code for every Atto compiler is maintained once in
[atto-lang/atto-common-source/stdlib](https://github.com/atto-lang/atto-common-source/tree/main/stdlib).
The target is that 50–80% of each compiler's `core`, `alloc` and `std` code comes from there
([plan](https://github.com/atto-lang/atto-common-source/blob/main/docs/STDLIB_SHARING_PLAN_V1.md)).

This repository does not pin any shared unit yet. When it starts shipping library code:

* **Write portable library code in atto-common-source, not here.** That covers algorithms,
  data structures, policies, codecs and checked arithmetic written in Atto. Keep only
  compiler-specific code here: primitive bindings, runtime adapters and backend-only exports.
* **Pin shared files; never copy them by hand** or from another compiler. Pins live in
  `vendor/atto-stdlib/lock.json` and are written by the `atto-stdlib` tool.
* Use the lowest layer a unit qualifies for: `core` (no heap, no OS), then `alloc`, then `std`.
* Check that this compiler accepts a unit before pinning it. A pin records source identity; it
  does not show that the unit compiles or runs here.

For the lock format and commands, see
[shared core, alloc and std source](https://github.com/atto-lang/atto-common-source/blob/main/docs/SHARED_STDLIB.md).
<!-- shared-stdlib:end -->
