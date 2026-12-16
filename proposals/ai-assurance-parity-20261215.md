# Assurance parity: wasmtime

Target boundary: host handles and component boundaries.

Reject unchecked evidence issuance, generic laundering, stale source revisions and missing inference effects. Host values must enter as untrusted data unless authenticated and checked by the trusted issuer. Preserve value binding through lowering and optimization. Qualify against atto-platform-conformance PR #2313 and atto-spec PR #872. Report AOT and zero-GC capability separately, without assuming target support.

Status: NOT_EXECUTED; proposal only.
