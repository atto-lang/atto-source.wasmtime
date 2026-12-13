# Candidate memoryless scalar guest profile

Status: experimental precompiler validation only; NOT a deployed runner profile.

The shared Rust compiler's closed scalar metadata guests export
`main: () -> i64` and `panic_code: mutable i32`, initialized to zero.
They do not require a linear memory, table, host import, start function,
or runtime capture allocation. Existing core-wasm.i64-v1 native AOT
admission instead requires an exported private bounded memory and does
not admit panic_code. Do not loosen that existing ABI.

The candidate memoryless-i64-v1 profile requires exactly those two
exports, exactly one declared mutable i32 global initialized to literal
zero, and no imports, memory sections (including empty ones), tables,
elements, data/data-count, start functions or tags. Apply the existing
strict scalar Wasm feature validator and check the compiled main
signature. Unrecognized exports and sections reject. The builder's
explicit check-only mode must not publish native artifacts. All
existing build/run/default/release gates remain intact.

A normal result is i64 with panic_code zero. Overflow is a trap with
panic_code one. The native runner must eventually implement this
normalization through an independently admitted profile, not infer a
profile from a caller-supplied native file. A trap without a recognized
code is not an arithmetic overflow receipt.

The Node fixture corpus is authored Wasm, not Atto-compiled source or
Wasmtime execution evidence. Real native precompiler execution requires
the existing locked Rust/Wasmtime toolchain. Strict AOT runner support,
authenticated deployment approval, OS isolation, actual Atto-produced
guest parity and full zero-GC qualification remain outstanding.

## Bounded check-only compilation

Before native code generation, this experimental profile caps the complete Wasm
snapshot at 1 MiB, declared functions/code bodies at 256, type groups at 256,
encoded body extent at 64 KiB, and expanded non-parameter locals per body at
4,096. These conservative staging budgets are not general Atto ABI limits or
a guarantee of native compilation time/RSS. The local-count guard checks
`count <= 4096 - total` before addition; the full-width QF_BV model
[`formal/memoryless-local-budget.smt2`](../formal/memoryless-local-budget.smt2)
checks four abstract obligations and two sensitivity controls. No native
compiler refinement or OS containment claim follows.

The independent fixture generator
[`tests/memoryless-static-wrapper.test.mjs`](../tests/memoryless-static-wrapper.test.mjs)
constructs 15 valid core Wasm modules: one repeated static-wrapper example,
four incompatible ABI shapes, and ten exact/one-over budget cases. Node
22.16.0 executed the positive wrapper example (69) in two independent
instances and checked panic-global independence. CI requires native check-only
acceptance/rejection with no published output, but native execution has not
yet been established. These are hand-authored portable binaries, not
Atto-source-compiled artifacts. Production execution remains disabled.

## Exact-byte cross-runtime evidence boundary

The source parity gate writes an exclusive local receipt only after all four
positive source cases have executed in both Node targets and both negative
compilations have failed without output. Each ordered row binds the source,
Wasm and ESM digests to the pinned public producer head. The native test checks
that head and all twelve digests using bounded regular-file snapshots; it
validates and compiles the exact Wasm vectors that were checked, not a reopened
path. This is test evidence within a trusted CI checkout, not a signed
attestation or authorization for native artifact loading.

Node 22.16.0 executed the receipt writer's 11 tests (canonical row ordering,
malformed/missing/duplicate rows or digests, and exclusive publication).
The reference SMT model formal/source-parity-receipt.smt2, exact Git blob
71de34c4fbf7d23afa017858bbf46f74a341941b, executed in Z3 4.13.3.0 with
three UNSAT and three SAT outcomes. Byte identity is conditional on no
collision for the compared digests and consuming the checked snapshot.
The SAT controls explicitly demonstrate the model does not prove hash
injectivity and that reopening after validation is not equivalent.
Rust receipt tests, actual compiler-produced artifact parity, and native
execution still require executed CI; no change to the production-denial gate.
