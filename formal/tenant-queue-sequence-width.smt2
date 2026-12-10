; Serialized u64 generation and per-generation sequence identity.
; The zero and maximum sequence values are reserved; the maximum generation
; cannot advance. Ticket equality also needs the other actual ticket fields.
(set-logic QF_BV)
(define-fun z () (_ BitVec 64) #x0000000000000000)
(define-fun one () (_ BitVec 64) #x0000000000000001)
(define-fun limit () (_ BitVec 64) #xffffffffffffffff)
(declare-const g (_ BitVec 64))
(declare-const s (_ BitVec 64))
(declare-const oldg (_ BitVec 64))
(declare-const olds (_ BitVec 64))
(define-fun advance ((x (_ BitVec 64))) (_ BitVec 64)
  (ite (= x limit) x (bvadd x one)))
(define-fun equal ((a (_ BitVec 64)) (b (_ BitVec 64)) (c (_ BitVec 64)) (d (_ BitVec 64))) Bool
  (and (= a c) (= b d)))
; Successful admission advances sequence strictly without wrap.
(push) (assert (distinct s z)) (assert (distinct s limit)) (assert (not (bvugt (advance s) s))) (check-sat) (pop)
(push) (assert (distinct s z)) (assert (= (advance s) z)) (check-sat) (pop)
(push) (assert (= s limit)) (assert (distinct (advance s) s)) (check-sat) (pop)
; A previously issued sequence cannot match the next sequence in one generation.
(push) (assert (bvult olds s)) (assert (equal g s g olds)) (check-sat) (pop)
; Reusing a sequence after a strictly newer generation cannot match an old ticket.
(push) (assert (bvult oldg g)) (assert (equal g s oldg s)) (check-sat) (pop)
; Generation advancement preserves ordering against all prior generations.
(push) (assert (bvult oldg g)) (assert (distinct g limit)) (assert (not (bvult oldg (advance g)))) (check-sat) (pop)
; Controls: dropping sequence, dropping generation, wrapping unchecked.
(push) (assert (bvult olds s)) (assert (= g g)) (assert (not (equal g s g olds))) (check-sat) (pop)
(push) (assert (bvult oldg g)) (assert (= s s)) (assert (not (equal g s oldg s))) (check-sat) (pop)
(push) (assert (= s limit)) (assert (= (bvadd s one) z)) (check-sat) (pop)
