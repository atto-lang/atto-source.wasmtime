# Shared line-ending host qualification v1

Canonical source corpus: common-source #314, Git blob 8502f060767c510d3552545a8110489fc63c76dc. This repository is a Wasmtime **host**, not an independent source compiler.

The test is intentionally ignored by default. Before running it, an independently reviewed producer must compile all nine positive sources from the exact hex corpus for the strict import-free scalar ABI (main: () -> i64, bounded exported private memory), recording producer repository, head, tree, compiler digest, each source SHA-256 and emitted Wasm SHA-256. Review the producer's three compile rejections separately. Reject missing, unsupported, or mismatched evidence; do not substitute hand-authored Wasm or rewrite source/ABI to obtain a passing receipt.

Stage the reviewed raw Wasm files and their reviewed SHA-256 pins in a trusted local directory, named by case ID. The opt-in test performs strict raw admission, safe build-side Wasmtime compilation and fuel-bounded guest execution. The test checks module bytes against the supplied pins, not independent authorization or source provenance: the reviewer must establish those separately. Do not use guest-supplied or untrusted input directories.

Run the ignored test only in a controlled development environment with the existing precompiler crate. No new CI secret, cross-org checkout, unsafe deserialization or change to the production loader is introduced.

Current state: **NOT_EXECUTED**. No reviewed producer artifacts are attached. This is a test-only build-side execution path, not evidence of compiler-free native AOT runtime execution. Existing strict AOT smoke remains a separate qualification requirement.
