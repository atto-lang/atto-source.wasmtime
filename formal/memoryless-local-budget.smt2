(set-logic QF_BV)
; Full-width model of the check-only local-group count admission guard.
; The loop maintains total <= 4096; no proof of parser or native compiler.
(declare-const total (_ BitVec 32))
(declare-const count (_ BitVec 32))
(define-fun cap () (_ BitVec 32) (_ bv4096 32))
(define-fun invariant () Bool (bvule total cap))
(define-fun admit () Bool (bvule count (bvsub cap total)))
(define-fun next () (_ BitVec 32) (ite admit (bvadd total count) total))
(define-fun exact () (_ BitVec 33) (bvadd ((_ zero_extend 1) total) ((_ zero_extend 1) count)))
; Inductive invariant across every admitted or rejected group.
(push)
(assert invariant)
(assert (bvugt next cap))
(check-sat)
(pop)
; Admitted addition cannot wrap and exactly matches widened arithmetic.
(push)
(assert (and invariant admit (distinct ((_ zero_extend 1) next) exact)))
(check-sat)
(pop)
; Guard is equivalent to the widened mathematical capacity test.
(push)
(assert (and invariant (distinct admit (bvule exact ((_ zero_extend 1) cap)))))
(check-sat)
(pop)
; Rejection leaves the previous count unchanged in this abstract step.
(push)
(assert (and invariant (not admit) (distinct next total)))
(check-sat)
(pop)
; Mutation controls: unchecked modular addition can falsely admit overflow;
; checking only the incoming group size can falsely admit a cumulative excess.
(push)
(assert (and invariant (bvule (bvadd total count) cap) (bvugt exact ((_ zero_extend 1) cap))))
(check-sat)
(pop)
(push)
(assert (and invariant (bvule count cap) (not admit)))
(check-sat)
(pop)
