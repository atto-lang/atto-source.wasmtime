; Two workers, two messages, arbitrary positive generation limit.
; Abstract serialized transitions; atomic commit/outbox and receiver dedup assumed.
(set-logic ALL)
(declare-datatypes () ((W (worker (live Bool) (gen Int))) (K (key (owner Int) (epoch Int) (committed Bool) (delivered Bool) (acked Bool) (outbox Bool)))))
(declare-const lim Int)
(declare-const w0 W)
(declare-const w1 W)
(declare-const k0 K)
(declare-const k1 K)
(declare-const w Int)
(declare-const target Int)
(declare-const op Int) ; 0 crash, 1 restart, 2 claim, 3 commit, 4 deliver, 5 ack
(declare-const token Int)
(assert (> lim 0))
(define-fun worker-ok ((x W)) Bool (and (<= 1 (gen x)) (<= (gen x) lim)))
(define-fun key-ok ((x K) (a W) (b W)) Bool
 (and (or (and (= (owner x) (- 1)) (= (epoch x) 0))
          (and (= (owner x) 0) (live a) (= (epoch x) (gen a)) (not (committed x)))
          (and (= (owner x) 1) (live b) (= (epoch x) (gen b)) (not (committed x))))
      (=> (delivered x) (committed x)) (=> (acked x) (delivered x))
      (= (outbox x) (and (committed x) (not (acked x))))))
(define-fun valid-worker () Bool (or (= w 0) (= w 1)))
(define-fun selected () W (ite (= w 0) w0 w1))
(define-fun crash () Bool (and (= op 0) valid-worker (live selected)))
(define-fun restart () Bool (and (= op 1) valid-worker (not (live selected)) (< (gen selected) lim)))
(define-fun next-worker ((x W) (i Int)) W
 (ite (= i w) (ite crash (worker false (gen x)) (ite restart (worker true (+ (gen x) 1)) x)) x))
(define-fun claim ((x K) (i Int)) Bool
 (and (= op 2) (= target i) valid-worker (live selected) (= (owner x) (- 1)) (not (committed x))))
(define-fun commit ((x K) (i Int)) Bool
 (and (= op 3) (= target i) valid-worker (live selected) (= (owner x) w) (= (epoch x) token) (= token (gen selected)) (not (committed x))))
(define-fun deliver ((x K) (i Int)) Bool (and (= op 4) (= target i) (outbox x) (not (delivered x))))
(define-fun ack ((x K) (i Int)) Bool (and (= op 5) (= target i) (outbox x) (delivered x)))
(define-fun next-key ((x K) (i Int)) K
 (ite (and crash (= (owner x) w)) (key (- 1) 0 (committed x) (delivered x) (acked x) (outbox x))
 (ite (claim x i) (key w (gen selected) false false false false)
 (ite (commit x i) (key (- 1) 0 true false false true)
 (ite (deliver x i) (key (owner x) (epoch x) (committed x) true (acked x) (outbox x))
 (ite (ack x i) (key (owner x) (epoch x) (committed x) (delivered x) true false) x))))))
(define-fun a () W (next-worker w0 0))
(define-fun b () W (next-worker w1 1))
(define-fun x () K (next-key k0 0))
(define-fun y () K (next-key k1 1))
(define-fun rank ((s K)) Int (ite (acked s) 0 (ite (delivered s) 1 (ite (committed s) 2 (ite (= (owner s) (- 1)) 4 3)))))
(define-fun durable ((s K) (t K)) Bool (and (=> (committed s) (committed t)) (=> (delivered s) (delivered t)) (=> (acked s) (acked t))))
(assert (and (worker-ok w0) (worker-ok w1) (key-ok k0 w0 w1) (key-ok k1 w0 w1)))
; 1 invariant preservation
(push)(assert (not (and (worker-ok a) (worker-ok b) (key-ok x a b) (key-ok y a b))))(check-sat)(pop)
; 2-3 peer isolation on message actions
(push)(assert (>= op 2))(assert (= target 0))(assert (distinct y k1))(check-sat)(pop)
(push)(assert (>= op 2))(assert (= target 1))(assert (distinct x k0))(check-sat)(pop)
; 4 crash cannot revoke peer owner
(push)(assert crash)(assert (distinct (owner k0) w))(assert (distinct x k0))(check-sat)(pop)
; 5 wrong worker cannot commit
(push)(assert (distinct (owner k0) w))(assert (commit k0 0))(check-sat)(pop)
; 6 stale token cannot commit
(push)(assert (distinct token (gen selected)))(assert (commit k0 0))(check-sat)(pop)
; 7 generation exhaustion cannot restart
(push)(assert (= (gen selected) lim))(assert restart)(check-sat)(pop)
; 8 durable monotonicity
(push)(assert (not (and (durable k0 x) (durable k1 y))))(check-sat)(pop)
; 9 duplicate commit rejected
(push)(assert (committed k0))(assert (commit k0 0))(check-sat)(pop)
; 10 every changed message action decreases aggregate rank by exactly one
(push)(assert (>= op 2))(assert (or (distinct x k0) (distinct y k1)))(assert (distinct (+ (rank x) (rank y)) (- (+ (rank k0) (rank k1)) 1)))(check-sat)(pop)
; 11 constructive drain with a live worker: choose next action for key 0
(push)(assert (or (live w0) (live w1)))(assert (> (rank k0) 0))(assert (= target 0))
(assert (= op (ite (committed k0) (ite (delivered k0) 5 4) (ite (= (owner k0) (- 1)) 2 3))))
(assert (= w (ite (= (owner k0) (- 1)) (ite (live w0) 0 1) (owner k0))))(assert (= token (gen selected)))
(assert (distinct (rank x) (- (rank k0) 1)))(check-sat)(pop)
; 12-14 covers: crash with peer claim, handoff commit, terminal ACK
(push)(assert crash)(assert (= w 0))(assert (= (owner k0) 1))(assert (= x k0))(check-sat)(pop)
(push)(assert (= w 1))(assert (commit k0 0))(assert (committed x))(check-sat)(pop)
(push)(assert (ack k0 0))(assert (= (rank x) 0))(check-sat)(pop)
