#!/usr/bin/env bash
set -euo pipefail
model="${1:-formal/tenant-invocation.smt2}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
z3 -smt2 "$model" > "$work/base"
printf '%s\n' unsat unsat unsat unsat unsat unsat sat sat sat sat sat sat sat | diff - "$work/base"
mutant() {
  local name="$1" before="$2" after="$3" query="$4"
  test "$(grep -F -c -- "$before" "$model")" = 1
  sed "s|$before|$after|" "$model" > "$work/$name.smt2"
  ! cmp -s "$model" "$work/$name.smt2"
  z3 -smt2 "$work/$name.smt2" > "$work/$name.log"
  test "$(wc -l < "$work/$name.log")" = 13
  test "$(sed -n "${query}p" "$work/$name.log")" = sat
  echo "TENANT_MUTANT_DETECTED $name query=$query"
}
mutant retirement '(define-fun retire () Bool (and authorized (not charged)))' '(define-fun retire () Bool false)' 2
mutant double-debit-count '(ite charged (_ bv1 2) (_ bv0 2))' '(ite charged (_ bv2 2) (_ bv0 2))' 3
mutant receipt-bypass '(and admitted set-ok lookup-ok call-ok receipt-ok (bvule unused allowance))' '(and admitted set-ok lookup-ok call-ok (bvule unused allowance))' 4
mutant retired-live '(define-fun next-live () Bool (and live (not retire)))' '(define-fun next-live () Bool live)' 2
mutant unauthorized-retire '(define-fun retire () Bool (and authorized (not charged)))' '(define-fun retire () Bool (not charged))' 1
mutant fuel-reset '(ite charged (bvsub balance (bvsub allowance unused)) balance)' '(ite charged request balance)' 3
mutant lookup-bypass '(and admitted set-ok lookup-ok call-ok receipt-ok (bvule unused allowance))' '(and admitted set-ok call-ok receipt-ok (bvule unused allowance))' 4
echo 'TENANT_INVOCATION_MUTATION_PASS mutations=7'
