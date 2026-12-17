# Native tenant admission and conserved fuel invariants

Scope: bounded host registry; no compiled AttoLang guest, Wasmtime implementation internals, production sandbox or real-time proof.

## Tenant identity

The admitted language is 1..128 ASCII characters from [A-Za-z0-9_.-], excluding the complete identifiers "." and "..". Since ASCII encodes as one byte and one UTF-16 code unit, the Rust byte-length and JavaScript string-length checks agree on all admitted identifiers. Every other Unicode scalar is rejected; isolated UTF-16 surrogates can only occur in the JS input domain and must also be rejected. The Rust unit test checks every representable BMP scalar in three positions and explicit boundaries; the JS counterpart is [atto-source.wasm #499](https://github.com/atto-lang/atto-source.wasm/pull/499).

## Fuel

Let M be MAX_FUEL, R the remaining lifetime balance, q the requested allowance, g the grant, and u the unused allowance. Admission requires 0 <= R <= M, 1 <= q <= M, and g=min(R,q)>0. A valid receipt requires 1 <= g <= R and 0 <= u <= g. The debit is R'=R-(g-u). Since 0 <= g-u <= g <= R, unsigned subtraction cannot underflow; 0 <= R' <= R <= M. Invalid receipts leave R unchanged. Inductively, for any finite sequence of accepted calls, R_n + sum(g_i-u_i)=R_0. A rejected operation cannot mint quota. Engine traps retire the Store in the registry; this algebra is a fuel-ledger invariant, not a proof of Wasmtime instruction metering or OS-level resource isolation.

The Rust bounded exploration checks actual admission/debit helpers against an independent spent-ledger oracle across reachable states over six calls. Full-width corrupt balances and requests are explicit negative cases. The proof above is algebraic; no SMT/Kani solver or native Cargo execution is claimed by this document.

## Consolidated full-width solver check

Incorporates the independent proof/workflow and sequence regression from [PR #1](https://github.com/atto-lang/atto-source.wasmtime/pull/1), with the sequence test restricted to admitted initial balances (PR #2 rejects over-budget states). The QF_BV reference model in `formal/tenant-fuel.smt2` now includes both maximum-balance guards. Local libz3 returned six UNSAT obligations and four SAT mutation/nonvacuity controls on exact Git blob `96326c3bdd99f24a91c8740bc764d4649d81d666`. This is a solver-checked reference arithmetic proof, not native implementation execution or verified exactly-once scheduling. The earlier paragraph describes the original algebraic-only pass; Rust execution remains pending.

## Synchronous invocation settlement reference

The `formal/tenant-invocation.smt2` model represents the single authorized call path in TenantRegistry::invoke: invalid input/authority does not retire a tenant; any error inside the authorized closure retires the Store; successful completion publishes exactly one debit. The solver checks six safety queries and seven SAT controls (five path witnesses and two mutation witnesses) across u64 values, with exact locally executed blob 23df364c9724f63794c9e8841546b0df1fe50c7d. Authentication, safe Rust exclusive registry access, engine receipts and synchronous execution are assumed, not proven. The debit-count and retirement outputs are model definitions; no Rust extraction, concurrent proof, actual fault injection or OS sandbox evidence is implied. Retired fuel is unreachable, not refunded. The earlier arithmetic model and tests remain mandatory.

### Actual mutation sensitivity

On 2026-12-04, the original invocation model was reconstructed locally and verified with `git hash-object` as `23df364c9724f63794c9e8841546b0df1fe50c7d`. The original ledger was six UNSAT and seven SAT. Seven actual textual model mutants were separately evaluated by local libz3: disabled retirement, duplicate debit count, receipt bypass, live-after-retirement, unauthorized retirement, fuel reset, and lookup bypass. Each made its designated previously UNSAT safety query SAT. The committed shell harness requires the same mutation outcomes in CI. This is proof sensitivity, not mutation testing of compiled Rust or a production isolation proof.

### Implementation fault-injection gate (authored, pending native execution)

The debug-only AOT counter smoke exercises six injected failures immediately before admission, fuel setup, typed lookup, guest call, engine receipt and debit, through the same private invocation implementation used by the normal no-op checkpoint path. It requires the exact injected error, ordered prefix, offender removal, stale-handle rejection, fresh-generation memory reset and independent peer fuel/counter state. Three corrupt balance and three invalid request cases exercise actual public invocation without injected checkpoints. The existing release-mode denial is also tested against the new smoke flag. This is a synchronous checkpoint test, not actual Wasmtime API failure injection at every stage or a concurrent proof. Native execution is NOT_EXECUTED until a stepful receipt exists.

## Initial engine receipt before publication (follow-up)

The initial allowance is finite and validated before Store instantiation. The
engine-reported unused fuel must be no greater than that exact allowance, not
merely no greater than MAX_FUEL. The new `checked_initial_fuel` helper checks
the receipt before constructing/publishing the handle, inserting the tenant or
advancing the generation. An error drops the unpublished Store; no new
generation or tenant entry is committed by that path. Zero unused fuel is
allowed at publication, but the subsequent invocation cannot obtain a positive
grant. This is a defensive check; it does not imply that Wasmtime actually
returns an invalid receipt.

The helper has 49 full-width boundary pairs and 4,290 bounded pairs authored
in Rust. Native execution is still NOT_EXECUTED. The reference
`formal/tenant-initial-fuel.smt2` model (blob
`416c0abae9adb16b880837755bef458b2ad8d98d`) was executed locally with
Z3 4.13.3.0: four UNSAT obligations and three SAT controls. It covers
widened conservation, invalid-receipt publication rejection, bounded
publication counters, and exhausted allowance. Publication is an abstract
atomic transition, not a proof of Rust allocation failure, concurrency, or
Wasmtime's engine implementation. The control witnesses include a cap-only
guard allowing a receipt above the initial allowance and ignoring a positive
setup charge. No production admission or native deserialization change.

PR #2 is the canonical integration candidate for the overlapping PR #1:
the stronger full-width proof and bounded tests retain the prior coverage
with out-of-range initial balances explicitly denied. PR #4 is separate.
The browser host's native-ID parity change is already present in its main
implementation and the exact test blob from PR #499 is also on main;
no duplicate patch is necessary. Browser worker quotas are not Wasmtime
instruction fuel, and no cross-host metering equivalence is claimed.

## Fail-closed durable retirement (candidate)

The earlier invocation and lifecycle models describe the empty-durable-queue case. A failed authorized invocation now closes guest/queue admission and moves the tenant to Quiescing; it releases the Store and slot only when every durable metadata ledger is empty. Otherwise it preserves the tenant and tickets for trusted cleanup, rejects guest invocation and same-ID admission, and requires explicit drained destruction. This is conservative quarantine, not a liveness guarantee or proof of physical cleanup; a broker must arrange actual completion/cancellation before issuing queue receipts. The new full-capacity reference uses a six-bit count, an abstract aggregate of up to 32 slots, and five full-width ledger counts. Native regression includes claimed work, blocked destruction/reopen and fresh-generation fencing; execution remains pending. No production admission or deserialization changes.
