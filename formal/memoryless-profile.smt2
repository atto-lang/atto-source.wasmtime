(set-logic QF_BV)
; Abstract profile admission: two-bit kind labels, section counts, shape.
; This is not a proof of wasmparser, Wasmtime or the native compiler.
(declare-const memory-sections (_ BitVec 2))
(declare-const globals (_ BitVec 2))
(declare-const exports (_ BitVec 2))
(declare-const first (_ BitVec 2))
(declare-const second (_ BitVec 2))
(declare-const private-i32 Bool)
(declare-const mutable-global Bool)
(declare-const initial-zero Bool)
(declare-const exact-main Bool)
(declare-const forbidden-section Bool)
(declare-const digest-match Bool)
; Export labels: 0 main, 1 panic_code, 2 memory, 3 other.
(define-fun pair ((a (_ BitVec 2)) (b (_ BitVec 2))) Bool
 (or (and (= first a) (= second b)) (and (= first b) (= second a))))
(define-fun scalar () Bool
 (and (= memory-sections #b00) (= globals #b01) (= exports #b10)
      (pair #b00 #b01) private-i32 mutable-global initial-zero exact-main
      (not forbidden-section) digest-match))
(define-fun legacy () Bool
 (and (= memory-sections #b01) (= exports #b10) (pair #b00 #b10) exact-main digest-match))
; Profile disjointness.
(push)
(assert (and scalar legacy))
(check-sat)
(pop)
; No extra/missing storage or exports, including duplicated identity.
(push)
(assert (and scalar (or (distinct memory-sections #b00) (distinct globals #b01)
                        (distinct exports #b10) (= first second))))
(check-sat)
(pop)
; Mandatory panic initializer and signature conditions.
(push)
(assert (and scalar (not (and private-i32 mutable-global initial-zero exact-main))))
(check-sat)
(pop)
; No admission on a forbidden section or digest mismatch.
(push)
(assert (and scalar (or forbidden-section (not digest-match))))
(check-sat)
(pop)
; Nonvacuity and sensitivity for omitting the memory-section guard.
(push)
(assert scalar)
(check-sat)
(pop)
(push)
(assert (and (= memory-sections #b01) (= globals #b01) (= exports #b10)
 (pair #b00 #b01) private-i32 mutable-global initial-zero exact-main
 (not forbidden-section) digest-match (not scalar)))
(check-sat)
(pop)
