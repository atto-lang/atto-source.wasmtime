; Abstract single-key durable recovery: atomic commit/outbox and receiver effect/dedup.
; One worker, bounded but arbitrary positive generation limit. No storage refinement.
(set-logic QF_LIA)
(declare-const limit Int)
(declare-const g Int)
(declare-const up Bool)
(declare-const q Int)
(declare-const c Bool)
(declare-const d Bool)
(declare-const a Bool)
(declare-const o Bool)
(declare-const op Int) ; 0 crash, 1 restart, 2 claim, 3 commit, 4 deliver, 5 ack
(declare-const token Int)
(assert (> limit 0))
(define-fun inv ((gen Int) (live Bool) (claim Int) (committed Bool) (delivered Bool) (acked Bool) (outbox Bool)) Bool
 (and (<= 1 gen) (<= gen limit) (or (= claim 0) (and live (= claim gen)))
      (=> delivered committed) (=> acked delivered) (= outbox (and committed (not acked)))))
(define-fun crash () Bool (and (= op 0) up))
(define-fun restart () Bool (and (= op 1) (not up) (< g limit)))
(define-fun claim () Bool (and (= op 2) up (not c) (= q 0)))
(define-fun commit () Bool (and (= op 3) up (= q g) (= token g) (not c)))
(define-fun deliver () Bool (and (= op 4) c o (not d)))
(define-fun ack () Bool (and (= op 5) o d))
(define-fun ng () Int (ite restart (+ g 1) g))
(define-fun nu () Bool (ite crash false (ite restart true up)))
(define-fun nq () Int (ite crash 0 (ite claim g q)))
(define-fun nc () Bool (or c commit))
(define-fun nd () Bool (or d deliver))
(define-fun na () Bool (or a ack))
(define-fun no () Bool (ite ack false (or o commit)))
; initial and inductive invariant
(push)(assert (not (inv 1 true 0 false false false false)))(check-sat)(pop)
(assert (inv g up q c d a o))
(push)(assert (not (inv ng nu nq nc nd na no)))(check-sat)(pop)
; stale authority, duplicate commit, restart exhaustion, durable monotonicity
(push)(assert (distinct token g))(assert commit)(check-sat)(pop)
(push)(assert c)(assert commit)(check-sat)(pop)
(push)(assert (= g limit))(assert restart)(check-sat)(pop)
(push)(assert (or (and c (not nc)) (and d (not nd)) (and a (not na))))(check-sat)(pop)
; acknowledgement requires receiver effect; outbox cannot be lost before ACK
(push)(assert (not d))(assert ack)(check-sat)(pop)
(push)(assert o)(assert (not na))(assert (not no))(check-sat)(pop)
; constructive enabled-action drain: when committed, choose deliver or ack
(push)(assert c)(assert (not a))(assert (= op (ite d 5 4)))(assert (not (or deliver ack)))(check-sat)(pop)
; witnesses
(push)(assert commit)(assert (not d))(assert no)(check-sat)(pop)
(push)(assert crash)(assert c)(assert o)(assert no)(check-sat)(pop)
(push)(assert restart)(assert (= ng limit))(check-sat)(pop)
