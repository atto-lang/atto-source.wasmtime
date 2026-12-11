; Abstract integer predicates for canonical queue-delivery-v1 lease guards.
; No clock, broker, storage, compiler lowering, or machine overflow refinement.
(set-logic QF_LIA)
(declare-const now Int)
(declare-const watermark Int)
(declare-const deadline Int)
(declare-const ttl Int)
(declare-const settled Int)
(declare-const token Int)
(declare-const epoch Int)
(declare-const proposed Int)
(define-fun clock-ok () Bool (and (>= now 0) (>= now watermark)))
(define-fun claim-ok () Bool (and clock-ok (>= ttl 1) (<= deadline now) (= settled 0)))
(define-fun complete-ok () Bool (and clock-ok (>= token 1) (< now deadline) (= token epoch) (= settled 0)))
(define-fun renew-ok () Bool (and complete-ok (< deadline proposed)))
; 1-8: deny rollback, negative clock, settled work, premature claim, expired completion,
; foreign/zero token, non-extension, and simultaneous claim and completion.
(push)(assert (< now watermark))(assert (or claim-ok complete-ok renew-ok))(check-sat)(pop)
(push)(assert (< now 0))(assert (or claim-ok complete-ok renew-ok))(check-sat)(pop)
(push)(assert (distinct settled 0))(assert (or claim-ok complete-ok renew-ok))(check-sat)(pop)
(push)(assert (> deadline now))(assert claim-ok)(check-sat)(pop)
(push)(assert (>= now deadline))(assert complete-ok)(check-sat)(pop)
(push)(assert (or (< token 1) (distinct token epoch)))(assert complete-ok)(check-sat)(pop)
(push)(assert (<= proposed deadline))(assert renew-ok)(check-sat)(pop)
(push)(assert (and claim-ok complete-ok))(check-sat)(pop)
; 9-10: zero TTL and renewal without completion authority.
(push)(assert (< ttl 1))(assert claim-ok)(check-sat)(pop)
(push)(assert renew-ok)(assert (not complete-ok))(check-sat)(pop)
; Reachability witnesses for legal claim at expiry, legal completion and renewal,
; and legal completion without extension.
(push)(assert claim-ok)(assert (= now deadline))(check-sat)(pop)
(push)(assert complete-ok)(check-sat)(pop)
(push)(assert renew-ok)(check-sat)(pop)
(push)(assert complete-ok)(assert (not renew-ok))(check-sat)(pop)
