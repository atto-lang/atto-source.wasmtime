#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
model=formal/DurableMultiworkerInduction.smt2
test "$(git hash-object --no-filters "$model")" = 4fc8336e60f46ebb449228ce5cc3b719e7727b4a
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
solve() {
  timeout 60s z3 -smt2 "$1" > "$tmp/out" 2> "$tmp/err"
  test ! -s "$tmp/err"
  test "$(wc -l < "$tmp/out")" -eq 14
  if grep -Ev '^(sat|unsat)$' "$tmp/out"; then return 1; fi
}
solve "$model"
{ for i in {1..11}; do echo unsat; done; for i in {1..3}; do echo sat; done; } | diff - "$tmp/out"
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
  printf 'MULTIWORKER_MUTANT_DETECTED %s query=%s\n' "$label" "$query"
}
mutate wrong-worker '(= (owner x) w) (= (epoch x) token)' '(= (epoch x) token)' 5
mutate stale-token '(= (epoch x) token) (= token (gen selected))' 'true' 6
mutate crash-peer '(and crash (= (owner x) w))' 'crash' 4
mutate restart-exhausted '(< (gen selected) lim)' '(<= (gen selected) lim)' 7
mutate early-ack '(and (= op 5) (= target i) (outbox x) (delivered x))' '(and (= op 5) (= target i) (outbox x))' 1
mutate lost-outbox '(key (- 1) 0 true false false true)' '(key (- 1) 0 true false false false)' 1
mutate claim-steal '(live selected) (= (owner x) (- 1)) (not (committed x))' '(live selected) (not (committed x))' 10
echo 'MULTIWORKER_INDUCTION_PASS baseline=14 mutants=7 statuses=112 ABSTRACT_ONLY'
