#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
model=formal/DurableRecoveryInduction.smt2
test "$(git hash-object --no-filters "$model")" = 3cd9076cad9564aa808d7ae7d76ef4317edf16cd
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
solve() {
  timeout 60s z3 -smt2 "$1" > "$tmp/out" 2> "$tmp/err"
  test ! -s "$tmp/err"
  test "$(wc -l < "$tmp/out")" -eq 12
  if grep -Ev '^(sat|unsat)$' "$tmp/out"; then return 1; fi
}
solve "$model"
{ for i in {1..9}; do echo unsat; done; for i in {1..3}; do echo sat; done; } | diff - "$tmp/out"
mutate() {
  local label=$1 old=$2 new=$3 query=$4 body prefix suffix
  body=$(cat "$model")
  test "$old" != "$new"
  [[ "$body" == *"$old"* ]]
  prefix=${body%%"$old"*}
  suffix=${body#*"$old"}
  [[ "$suffix" != *"$old"* ]]
  printf '%s%s%s\n' "$prefix" "$new" "$suffix" > "$tmp/mutant.smt2"
  solve "$tmp/mutant.smt2"
  test "$(sed -n "${query}p" "$tmp/out")" = sat
  printf 'RECOVERY_MUTANT_DETECTED %s query=%s\n' "$label" "$query"
}
mutate stale-token '(= token g)' 'true' 3
mutate duplicate-commit '(= token g) (not c)' '(= token g)' 4
mutate restart-exhausted '(< g limit)' '(<= g limit)' 5
mutate early-ack '(and (= op 5) o d)' '(and (= op 5) o)' 7
mutate lost-outbox '(ite ack false (or o commit))' '(ite ack false o)' 2
echo 'RECOVERY_INDUCTION_PASS baseline=12 mutants=5 statuses=72 ABSTRACT_ONLY'
