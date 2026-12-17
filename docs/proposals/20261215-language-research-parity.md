# Austral/Koka/Pony/D parity

Tracks #125. Proposed, NOT_EXECUTED.

Canonical specification: https://github.com/atto-lang/atto-spec/pull/866, https://github.com/atto-lang/atto-spec/pull/867, https://github.com/atto-lang/atto-spec/pull/868, https://github.com/atto-lang/atto-spec/pull/869.

Audit existing frontend, IR and runtime support before changing syntax. Qualify linear/affine resources, structural linearity, authority narrowing, checked arithmetic, transitive effects and effect polymorphism, one-shot deterministic handlers, RC elimination and uniqueness reuse, isolated transfer, deep immutability, identity handles, closure captures, CTFE and introspection, noalloc contracts, scope cleanup, trusted boundaries, lazy fusion, serializers, ABI and specialization.

Negative controls: double consumption, leaked obligation, capability escalation, overflow, undeclared effect, duplicate continuation, reuse with live loan, use after send, mutable reachable alias, escaped borrow, CTFE I/O, hidden allocation, early reclaim before physical completion, unsafe escape, reordered effects and ABI mismatch.

Run canonical executable fixtures; report VERIFIED/PARTIAL/FAILED/NOT_EXECUTED/UNSUPPORTED/NOT_IMPLEMENTED. Preserve full AOT and explicit effects; document target and host GC constraints. No implementation claim.
