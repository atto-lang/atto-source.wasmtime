; Abstract serialized two-ticket durable refund product, not runtime refinement.
; Immutable distinct ticket identities, authenticated request and no store rollback assumed.
(set-logic QF_LIA)
(declare-const a Int)
(declare-const b Int)
(declare-const used Int)
(declare-const r0 Bool)
(declare-const r1 Bool)
(declare-const s0 Bool)
(declare-const s1 Bool)
(declare-const target Int)
(declare-const op Int) ; 0 refund, 1 acknowledge, 2 crash
(declare-const auth Bool)
(declare-const pre Bool)
(assert (and (> a 0) (> b 0)))
(define-fun inv ((u Int) (x Bool) (y Bool) (p Bool) (q Bool)) Bool
 (and (>= u 0) (= u (+ (ite x 0 a) (ite y 0 b))) (=> p x) (=> q y)))
(assert (inv used r0 r1 s0 s1))
(define-fun apply0 () Bool (and (= op 0) (= target 0) auth (not pre) (not r0)))
(define-fun apply1 () Bool (and (= op 0) (= target 1) auth (not pre) (not r1)))
(define-fun ack0 () Bool (and (= op 1) (= target 0) auth r0))
(define-fun ack1 () Bool (and (= op 1) (= target 1) auth r1))
(define-fun u2 () Int (- used (ite apply0 a 0) (ite apply1 b 0)))
(define-fun r02 () Bool (or r0 apply0))
(define-fun r12 () Bool (or r1 apply1))
(define-fun s02 () Bool (or s0 ack0))
(define-fun s12 () Bool (or s1 ack1))
; 1 conservation and settlement authority
(push)(assert (not (inv u2 r02 r12 s02 s12)))(check-sat)(pop)
; 2 one request cannot debit both tickets
(push)(assert apply0)(assert apply1)(check-sat)(pop)
; 3 target 0 preserves peer receipt and settlement
(push)(assert (= target 0))(assert (or (distinct r12 r1) (distinct s12 s1)))(check-sat)(pop)
; 4 target 1 preserves peer receipt and settlement
(push)(assert (= target 1))(assert (or (distinct r02 r0) (distinct s02 s0)))(check-sat)(pop)
; 5 retry cannot debit already refunded ticket
(push)(assert (= target 0))(assert r0)(assert (distinct u2 used))(check-sat)(pop)
; 6 unauthorized, invalid target, crash or precommit refund failure stutters
(push)(assert (or (not auth) (and (distinct target 0) (distinct target 1)) (= op 2) (and (= op 0) pre)))
(assert (or (distinct u2 used) (distinct r02 r0) (distinct r12 r1) (distinct s02 s0) (distinct s12 s1)))(check-sat)(pop)
; 7 both tickets settled implies no charge remains
(push)(assert s02)(assert s12)(assert (distinct u2 0))(check-sat)(pop)
; 8 acknowledgements cannot refund
(push)(assert (= op 1))(assert (distinct u2 used))(check-sat)(pop)
; 9-12 witnesses: both refunds possible, lost reply recovery, peer retains charge
(push)(assert apply0)(assert (not r1))(assert (= u2 b))(check-sat)(pop)
(push)(assert apply1)(assert r0)(assert (= u2 0))(check-sat)(pop)
(push)(assert (= op 0))(assert (= target 0))(assert auth)(assert r0)(assert (not s0))(assert (= u2 used))(check-sat)(pop)
(push)(assert ack0)(assert (not r1))(assert s02)(assert (= u2 b))(check-sat)(pop)
