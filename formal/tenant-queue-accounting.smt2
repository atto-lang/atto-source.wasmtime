; Serialized queue accounting abstraction; counters are unsigned 64-bit.
; Entry bytes are positive and each accepted enqueue consumes one slot.
; Settlement is trusted and supplies the exact stored entry size.
(set-logic QF_BV)
(declare-const n (_ BitVec 64))
(declare-const b (_ BitVec 64))
(declare-const capN (_ BitVec 64))
(declare-const capB (_ BitVec 64))
(declare-const w (_ BitVec 64))
(define-fun zero () (_ BitVec 64) (_ bv0 64))
(define-fun one () (_ BitVec 64) (_ bv1 64))
(define-fun valid ((n (_ BitVec 64)) (b (_ BitVec 64))) Bool
 (and (bvule n capN) (bvule b capB) (bvule n b) (= (= n zero) (= b zero))))
(define-fun enqueue () Bool
 (and (bvult n capN) (distinct w zero) (bvule w (bvsub capB b))))
; Other live entries each occupy at least one byte; a final entry owns all remaining bytes.
(define-fun settle () Bool
 (and (distinct n zero) (distinct w zero) (bvule w b)
      (bvule (bvsub n one) (bvsub b w))
      (= (= n one) (= b w))))
(assert (valid n b))
(assert (distinct capN zero))
(assert (distinct capB zero))
; Admission preserves all accounting invariants.
(push) (assert enqueue) (assert (not (valid (bvadd n one) (bvadd b w)))) (check-sat) (pop)
; Admission cannot wrap the slot or byte counters.
(push) (assert enqueue) (assert (or (not (bvugt (bvadd n one) n)) (not (bvugt (bvadd b w) b)))) (check-sat) (pop)
; Valid settlement preserves the accounting invariants.
(push) (assert settle) (assert (not (valid (bvsub n one) (bvsub b w)))) (check-sat) (pop)
; Valid settlement strictly decreases both counters.
(push) (assert settle) (assert (or (not (bvult (bvsub n one) n)) (not (bvult (bvsub b w) b)))) (check-sat) (pop)
; A nonempty queue cannot have zero accounted bytes.
(push) (assert (distinct n zero)) (assert (= b zero)) (check-sat) (pop)
; Boundary: a full byte budget cannot admit a positive entry.
(push) (assert (= b capB)) (assert enqueue) (check-sat) (pop)
; Negative control: addition before checking quota wraps and falsely admits.
(push) (assert (distinct w zero)) (assert (bvult n capN)) (assert (bvule (bvadd b w) capB)) (assert (not enqueue)) (check-sat) (pop)
; Negative control: missing byte charge on an empty queue.
(push) (assert (= n zero)) (assert enqueue) (assert (not (valid (bvadd n one) b))) (check-sat) (pop)
; Negative control: unchecked settlement can remove too many bytes.
(push) (assert (distinct n zero)) (assert (bvugt w b)) (assert (bvugt (bvsub b w) b)) (check-sat) (pop)
