# Native tenant fuel proof

The QF_BV model uses the full unsigned 64-bit domain and matches the admission and debit expressions in aot-host/run/src/tenant_fuel.rs (original implementation blob 0ec0101f47c1fb8c202b9588f77608776ffe9fd0). Five safety violations are UNSAT; three SAT controls demonstrate reset/unchecked-unused mutants and a valid positive charge. Local libz3 executed the exact proof blob a5fd23e6693e50cc2d668686c2a794a2219b0063 with that ledger on 2026-12-04.

This is a reference arithmetic proof, not an automated Rust refinement proof, Wasmtime engine proof, concurrent scheduler proof, or source-compiled AttoLang guest result. The independent neighbor witness is nonvacuity only; serial registry authority and exactly-once debit are separate obligations. The Rust tests check actual arithmetic, but have not run locally (Rust toolchain unavailable). The exact-head workflow is required for executable Rust evidence. Other backends may reuse the reference model only if they use the same unsigned hard-fuel contract; scheduler fairness and reductions are distinct from lifetime fuel. Never infer production sandbox safety from this proof.

## Consolidated contract

The historical model is retained as `formal/tenant-fuel-legacy-reference.smt2` for provenance only. The current `formal/tenant-fuel.smt2` and Rust implementation additionally reject balances above MAX_FUEL, including u64::MAX; the older unrestricted-balance sequence is not a valid current admission. The current workflow must pass both reference models and the stricter native tests. Historical model success does not qualify the consolidated runtime.
