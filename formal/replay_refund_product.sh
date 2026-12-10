#!/usr/bin/env bash
# Reference-only proof: exact transcripts and intentional weakened models.
set -euo pipefail
export LC_ALL=C
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
single=formal/RefundDurableReceipt.smt2
pair=formal/RefundTwoTicketIsolation.smt2
test "$(git hash-object --no-filters "$single")" = 1e1b4e6ab709061ad08e10b465edcdd35c63da7e
test "$(git hash-object --no-filters "$pair")" = 46b8e9e80bfb6cb4ebca467332c02e92e34ff933
solve() {
  timeout 60s z3 -smt2 "$1" > "$tmp/out" 2> "$tmp/err"
  test ! -s "$tmp/err"
  test "$(wc -l < "$tmp/out")" -eq "$2"
  if grep -Ev '^(sat|unsat)$' "$tmp/out"; then return 1; fi
}
baseline() {
  solve "$1" "$2"
  { for ((i=0;i<8;i++)); do echo unsat; done; for ((i=8;i<$2;i++)); do echo sat; done; } | diff - "$tmp/out"
}
mutate() {
  local file=$1 n=$2 label=$3 old=$4 new=$5 query=$6 body prefix suffix
  body=$(cat "$file")
  test "$old" != "$new"
  [[ "$body" == *"$old"* ]]
  prefix=${body%%"$old"*}
  suffix=${body#*"$old"}
  [[ "$suffix" != *"$old"* ]]
  printf '%s%s%s\n' "$prefix" "$new" "$suffix" > "$tmp/mutant.smt2"
  solve "$tmp/mutant.smt2" "$n"
  test "$(sed -n "${query}p" "$tmp/out")" = sat
  printf 'REFUND_MUTANT_DETECTED %s query=%s\n' "$label" "$query"
}
baseline "$single" 11
mutate "$single" 11 duplicate '(not receipt)))' 'true))' 3
mutate "$single" 11 split '(or receipt apply)' 'receipt' 2
mutate "$single" 11 early-ack '(and (= op 1) auth receipt)' '(and (= op 1) auth)' 5
mutate "$single" 11 precommit-fault '(not pre-fault)' 'true' 4
baseline "$pair" 12
mutate "$pair" 12 cross-ticket '(and (= op 0) (= target 1) auth (not pre) (not r1))' '(and (= op 0) auth (not pre) (not r1))' 2
mutate "$pair" 12 duplicate-two '(and (= op 0) (= target 0) auth (not pre) (not r0))' '(and (= op 0) (= target 0) auth (not pre))' 5
mutate "$pair" 12 split-two '(or r0 apply0)' 'r0' 1
mutate "$pair" 12 early-ack-two '(and (= op 1) (= target 0) auth r0)' '(and (= op 1) (= target 0) auth)' 1
mutate "$pair" 12 fault-two '(and (= op 0) (= target 0) auth (not pre) (not r0))' '(and (= op 0) (= target 0) auth (not r0))' 6
echo 'REFUND_PRODUCT_PASS baseline=23 mutants=9 statuses=127 ABSTRACT_ONLY'
