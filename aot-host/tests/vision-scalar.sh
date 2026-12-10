#!/usr/bin/env bash
set -euo pipefail
test "$#" = 1
compiler="$(realpath "$1")"
test -x "$compiler"
test "$(sha256sum "$compiler" | cut -d' ' -f1)" = "${VISION_COMPILER_SHA256:?compiler digest required}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cargo build --locked --manifest-path aot-host/precompile/Cargo.toml --bin oreslang-aot-build
cargo build --locked --manifest-path aot-host/run/Cargo.toml --bin oreslang-aot-run
builder="$root/aot-host/precompile/target/debug/oreslang-aot-build"
runner="$root/aot-host/run/target/debug/oreslang-aot-run"
for name in budget overlap wrong-oracle; do
  source="aot-host/tests/vision-scalar/$name.atto"
  timeout 30 "$compiler" --target=wasm32 "$source" > "$tmp/$name.ll"
  test -s "$tmp/$name.ll"
  clang --target=wasm32 -x ir -Oz -nostdlib -Wl,--no-entry -Wl,--export=main -Wl,--export-memory -Wl,--initial-memory=131072 -Wl,--max-memory=131072 "$tmp/$name.ll" -o "$tmp/$name.wasm"
  "$builder" "$tmp/$name.wasm" "$(sha256sum "$tmp/$name.wasm" | cut -d' ' -f1)" "$tmp/$name.cwasm" > "$tmp/$name.meta"
  pin="$(sed -n 's/^aot_sha256=//p' "$tmp/$name.meta")"
  [[ "$pin" =~ ^[a-f0-9]{64}$ ]]
  test "$(sha256sum "$tmp/$name.cwasm" | cut -d' ' -f1)" = "$pin"
  sha256sum "$source" "$tmp/$name.wasm" "$tmp/$name.cwasm"
done
pin="$(sed -n 's/^aot_sha256=//p' "$tmp/budget.meta")"
if timeout 10 "$runner" "$tmp/budget.cwasm" "$pin" > "$tmp/default.stdout" 2> "$tmp/default.stderr"; then
  echo 'Default runtime unexpectedly accepted caller pin' >&2; exit 1
fi
grep -q 'AOT execution is disabled unless' "$tmp/default.stderr"
test ! -s "$tmp/default.stdout"
cargo build --locked --manifest-path aot-host/run/Cargo.toml --bin oreslang-aot-run --features insecure-dev-caller-pin
cargo tree --locked --manifest-path aot-host/run/Cargo.toml --features insecure-dev-caller-pin > "$tmp/runtime-tree.txt"
if grep -E 'wasmtime(-internal)?-(cranelift|winch)' "$tmp/runtime-tree.txt"; then exit 1; fi
for name in budget overlap wrong-oracle; do
  pin="$(sed -n 's/^aot_sha256=//p' "$tmp/$name.meta")"
  expected=42
  if test "$name" = wrong-oracle; then expected=1; fi
  actual="$(timeout 10 "$runner" "$tmp/$name.cwasm" "$pin")"
  test "$actual" = "$expected"
  printf '%s result=%s\n' "$name" "$actual"
done
test "$(sha256sum "$compiler" | cut -d' ' -f1)" = "$VISION_COMPILER_SHA256"
echo WASMTIME_VISION_DEV_AOT_PASS cases=16 wrong_oracle=1 default_denial=1
