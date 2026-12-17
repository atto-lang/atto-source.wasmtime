; Abstract serialized resource accounting: two independent actor lanes.
; Confirmation is not physical release authority. Release requires a trusted receipt.
(set-logic QF_LIA)
(declare-const a Int)
(declare-const b Int)
(declare-const free Int)
(declare-const cap Int)
(declare-const lane Bool)
(declare-const confirmed Bool)
(declare-const receipt Bool)
(declare-const amount Int)
(define-fun invariant () Bool (and (>= a 0) (>= b 0) (>= free 0) (= (+ a b free) cap)))
(define-fun selected () Int (ite lane b a))
(define-fun admit () Bool (and confirmed receipt (> amount 0) (<= amount selected)))
(define-fun a2 () Int (ite (and admit (not lane)) (- a amount) a))
(define-fun b2 () Int (ite (and admit lane) (- b amount) b))
(define-fun free2 () Int (ite admit (+ free amount) free))
(assert invariant)
; Preservation, conservation, non-selected lane isolation.
(push) (assert (or (< a2 0) (< b2 0) (< free2 0))) (check-sat) (pop)
(push) (assert (distinct (+ a2 b2 free2) cap)) (check-sat) (pop)
(push) (assert (or (and lane (distinct a2 a)) (and (not lane) (distinct b2 b)))) (check-sat) (pop)
; Failure atomicity; physical receipt required; bounded release.
(push) (assert (not admit)) (assert (or (distinct a2 a) (distinct b2 b) (distinct free2 free))) (check-sat) (pop)
(push) (assert (not receipt)) (assert (> free2 free)) (check-sat) (pop)
(push) (assert (not confirmed)) (assert (> free2 free)) (check-sat) (pop)
(push) (assert (> amount selected)) (assert (> free2 free)) (check-sat) (pop)
; Strict progress of charged debt on successful release.
(push) (assert admit) (assert (>= (+ a2 b2) (+ a b))) (check-sat) (pop)
; Nonvacuity: valid releases in each lane; unconfirmed and missing receipt rejected.
(push) (assert admit) (assert lane) (check-sat) (pop)
(push) (assert admit) (assert (not lane)) (check-sat) (pop)
; Mutant witnesses: omit receipt; allow overdraft; debit both lanes.
(push) (assert (and confirmed (not receipt) (> amount 0) (<= amount selected))) (assert (not admit)) (check-sat) (pop)
(push) (assert (and confirmed receipt (> amount selected) (> amount 0))) (assert (not admit)) (check-sat) (pop)
(push) (assert admit) (assert lane) (assert (distinct (- a amount) a2)) (check-sat) (pop)
