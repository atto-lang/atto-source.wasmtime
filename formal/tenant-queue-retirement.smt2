; Serialized queue-count abstraction of Wasmtime fault retirement.
; q counts unclaimed entries, r counts claimed entries. Trusted settlement only.
(set-logic QF_LIA)
(declare-const p Int)
(declare-const q Int)
(declare-const r Int)
(declare-const g Int)
(declare-const ticket Int)
(declare-const e Int)
(define-fun valid ((p Int) (q Int) (r Int)) Bool
  (and (<= 0 p 2) (>= q 0) (>= r 0) (=> (= p 2) (= (+ q r) 0))))
; Events: 0 enqueue, 1 claim, 2 finish, 3 cancel, 4 fault, 5 shutdown, 6 destroy.
(define-fun enqueue () Bool (and (= p 0) (= e 0)))
(define-fun claim () Bool (and (= p 0) (= e 1) (> q 0) (= ticket g)))
(define-fun finish () Bool (and (< p 2) (= e 2) (> r 0) (= ticket g)))
(define-fun cancel () Bool (and (< p 2) (= e 3) (> q 0) (= ticket g)))
(define-fun nq () Int (+ q (ite enqueue 1 0) (ite (or claim cancel) (- 1) 0)))
(define-fun nr () Int (+ r (ite claim 1 0) (ite finish (- 1) 0)))
(define-fun np () Int
  (ite (and (= p 0) (= e 4)) (ite (= (+ q r) 0) 2 1)
    (ite (and (= p 0) (= e 5)) 1
      (ite (and (= p 1) (= e 6) (= (+ q r) 0)) 2 p))))
(assert (valid p q r))
(assert (> g 0))
; Inductive closure.
(push) (assert (not (valid np nq nr))) (check-sat) (pop)
; Fault with outstanding debt retains the generation in quiescence.
(push) (assert (= p 0)) (assert (= e 4)) (assert (> (+ q r) 0)) (assert (distinct np 1)) (check-sat) (pop)
; Quiescence cannot admit or claim new work.
(push) (assert (= p 1)) (assert (or enqueue claim (= np 0))) (check-sat) (pop)
; No removal while debt remains.
(push) (assert (> (+ q r) 0)) (assert (= np 2)) (check-sat) (pop)
; Claim transfers one obligation, never manufactures or destroys debt.
(push) (assert claim) (assert (distinct (+ nq nr) (+ q r))) (check-sat) (pop)
; Each successful settlement decreases the rank by exactly one.
(push) (assert (or finish cancel)) (assert (distinct (+ nq nr) (- (+ q r) 1))) (check-sat) (pop)
; A stale ticket cannot claim or settle work.
(push) (assert (distinct ticket g)) (assert (or claim finish cancel)) (check-sat) (pop)
; Removed state absorbs all modeled events.
(push) (assert (= p 2)) (assert (or (distinct np p) (distinct nq q) (distinct nr r))) (check-sat) (pop)
; Mutants: omit queued debt, omit running debt, omit generation guard.
(push) (assert (= p 1)) (assert (= e 6)) (assert (= r 0)) (assert (> q 0)) (assert (not (valid 2 q r))) (check-sat) (pop)
(push) (assert (= p 1)) (assert (= e 6)) (assert (= q 0)) (assert (> r 0)) (assert (not (valid 2 q r))) (check-sat) (pop)
(push) (assert (= p 1)) (assert (= e 2)) (assert (> r 0)) (assert (distinct ticket g)) (assert (not finish)) (check-sat) (pop)
