; Abstract 64-bit atomic compare/exchange issuer. Two contenders, arbitrary reads.
; CAS linearization assumed; retries and language memory model not proved.
(set-logic QF_BV)
(declare-const n (_ BitVec 64))
(declare-const a (_ BitVec 64))
(declare-const b (_ BitVec 64))
(define-fun valid ((x (_ BitVec 64))) Bool (and (distinct x #x0000000000000000) (distinct x #xffffffffffffffff)))
(define-fun ok ((cur (_ BitVec 64)) (seen (_ BitVec 64))) Bool (and (valid seen) (= cur seen)))
(define-fun next ((cur (_ BitVec 64)) (seen (_ BitVec 64))) (_ BitVec 64) (ite (ok cur seen) (bvadd cur #x0000000000000001) cur))
(define-fun n1 () (_ BitVec 64) (next n a))
(define-fun n2 () (_ BitVec 64) (next n1 b))
; Safety: sentinel and zero are non-issuable; monotonic state; no duplicate success.
(push)(assert (ok n a))(assert (= a #x0000000000000000))(check-sat)(pop)
(push)(assert (ok n a))(assert (= a #xffffffffffffffff))(check-sat)(pop)
(push)(assert (bvult n1 n))(check-sat)(pop)
(push)(assert (bvult n2 n1))(check-sat)(pop)
(push)(assert (ok n a))(assert (ok n1 b))(assert (= a b))(check-sat)(pop)
(push)(assert (= n #xffffffffffffffff))(assert (distinct n2 n))(check-sat)(pop)
(push)(assert (distinct a n))(assert (distinct n1 n))(check-sat)(pop)
(push)(assert (= n #xfffffffffffffffe))(assert (= a n))(assert (or (distinct n1 #xffffffffffffffff) (ok n1 b)))(check-sat)(pop)
; Positive controls: same snapshot has exactly one winner; successive snapshots both succeed.
(push)(assert (= n #x0000000000000001))(assert (= a n))(assert (= b n))(assert (ok n a))(assert (not (ok n1 b)))(check-sat)(pop)
(push)(assert (= n #x0000000000000001))(assert (= a n))(assert (= b n1))(assert (ok n a))(assert (ok n1 b))(check-sat)(pop)
; Defect witnesses: stale CAS accepted; terminal increment wraps.
(push)(assert (valid a))(assert (= n a))(assert (= b a))(assert (ok n a))(assert (valid b))(assert (distinct b n1))(check-sat)(pop)
(push)(assert (= n #xffffffffffffffff))(assert (= (bvadd n #x0000000000000001) #x0000000000000000))(check-sat)(pop)
