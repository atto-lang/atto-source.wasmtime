; Abstract STOP trace-length interval. Serialized transition model only.
(set-logic QF_LIA)
(declare-const A Int)
(declare-const Q Int)
(declare-const C Int)
(declare-const q Int)
(declare-const r Int)
(declare-const d Int)
(declare-const o Int)
(declare-const w Int)
(declare-const p Int)
(declare-const u Int)
(define-fun valid ((q Int) (r Int) (d Int) (o Int) (w Int) (p Int) (u Int)) Bool
  (and (<= 0 q) (<= q Q) (>= r 0) (>= d 0) (>= o 0)
       (<= (+ q r d o) A) (<= 0 w) (<= w C) (>= p 0)
       (<= (+ r p) w) (<= 0 u) (<= u 1)
       (=> (= u 0) (and (= q 0) (= d 0)))))
(define-fun m ((x Int) (y Int)) Int (ite (<= x y) x y))
(define-fun rank ((q Int) (r Int) (d Int) (o Int) (w Int) (p Int) (u Int)) Int
  (+ (* 2 q) r d o w p u))
(define-fun low ((q Int) (r Int) (d Int) (o Int) (w Int) (p Int) (u Int)) Int
  (- (rank q r d o w p u) (m q p)))
(define-fun R () Int (rank q r d o w p u))
(define-fun L () Int (low q r d o w p u))
(assert (and (>= A 0) (> Q 0) (> C 0) (valid q r d o w p u)))
; 1: lower potential is nonnegative and no greater than upper.
(push) (assert (or (< L 0) (> L R))) (check-sat) (pop)
; 2: lower potential vanishes only at the same terminal state.
(push) (assert (xor (= L 0) (= R 0))) (check-sat) (pop)
; Each guarded atomic transition preserves the invariant and loses at most
; one unit of lower potential; claim loses two upper units, others one.
(define-fun good ((nq Int) (nr Int) (nd Int) (no Int) (nw Int) (np Int) (nu Int) (delta Int)) Bool
  (and (valid nq nr nd no nw np nu)
       (= (rank nq nr nd no nw np nu) (- R delta))
       (<= 0 (- L (low nq nr nd no nw np nu)))
       (<= (- L (low nq nr nd no nw np nu)) 1)))
; 3: all nine edges.
(push)
(assert (or
 (and (> q 0) (> p 0) (not (good (- q 1) (+ r 1) d o w (- p 1) u 2)))
 (and (> q 0) (= u 1) (not (good (- q 1) r (+ d 1) o w p u 1)))
 (and (> q 0) (not (good (- q 1) r d (+ o 1) w p u 1)))
 (and (> d 0) (not (good q r (- d 1) o w p u 1)))
 (and (> o 0) (not (good q r d (- o 1) w p u 1)))
 (and (> r 0) (not (good q (- r 1) d o w p u 1)))
 (and (> p 0) (not (good q r d o w (- p 1) u 1)))
 (and (> w (+ r p)) (not (good q r d o (- w 1) p u 1)))
 (and (= u 1) (= q 0) (= d 0) (not (good q r d o w p 0 1)))))
(check-sat) (pop)
; 4: a positive number of requested claims can always take one claim,
; decreasing the remaining claim budget by one.
(declare-const k Int)
(push) (assert (and (> k 0) (<= k (m q p))))
(assert (or (<= q 0) (<= p 0) (not (good (- q 1) (+ r 1) d o w (- p 1) u 2))
            (not (= (m (- q 1) (- p 1)) (- (m q p) 1)))))
(check-sat) (pop)
; A deterministic claim-free successor at every positive rank.
(define-fun nq () Int (ite (> q 0) (- q 1) q))
(define-fun nr () Int (ite (and (= q 0) (= d 0) (= o 0) (> r 0)) (- r 1) r))
(define-fun nd () Int (ite (> q 0) (+ d 1) (ite (> d 0) (- d 1) d)))
(define-fun no () Int (ite (and (= q 0) (= d 0) (> o 0)) (- o 1) o))
(define-fun np () Int (ite (and (= q 0) (= d 0) (= o 0) (= r 0) (> p 0)) (- p 1) p))
(define-fun nw () Int (ite (and (= q 0) (= d 0) (= o 0) (= r 0) (= p 0) (> w 0)) (- w 1) w))
(define-fun nu () Int (ite (and (= q 0) (= d 0) (= o 0) (= r 0) (= p 0) (= w 0)) 0 u))
; 5: valid unit successor and exact decrement.
(push) (assert (> R 0)) (assert (not (good nq nr nd no nw np nu 1))) (check-sat) (pop)
; 6: nonempty interval witness (a claim is possible).
(push) (assert (> (m q p) 0)) (check-sat) (pop)
; 7: a nonclaim can consume a future claim opportunity (zero low loss).
(push) (assert (> p 0)) (assert (= L (low q r d o w (- p 1) u))) (check-sat) (pop)
