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
