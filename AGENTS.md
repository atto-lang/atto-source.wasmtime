# Agent guidance

Follow [canonical organization policy](https://github.com/atto-lang/.github/blob/main/AGENTS.md), exact-head CI, and independent review/security gates. Preserve separate precompiler and runner builds, pinned lockfiles, compiler-free runtime and default/release execution denial. Never enable caller-pinned native artifact deserialization in production. Distinguish host tests, C/LLVM-generated Wasm execution, source-compiled AttoLang execution and production security evidence. Coordinate guest ABI with atto-source.wasm and shared conformance repositories.
