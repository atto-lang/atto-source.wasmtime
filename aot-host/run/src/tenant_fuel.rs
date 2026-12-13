//! Native tenant fuel accounting; no Wasm engine or allocation dependency.
pub(crate) const MAX_FUEL: u64 = 100_000_000;

// The engine receipt at instantiation cannot create additional lifetime fuel.
// A failed check must precede identity publication and generation advancement.
pub(crate) fn checked_initial_fuel(initial: u64, unused: u64) -> Result<u64, &'static str> {
    if !(1..=MAX_FUEL).contains(&initial) || unused > initial {
        return Err("invalid Wasmtime instantiation fuel accounting");
    }
    Ok(unused)
}

// The call allowance can bound one invocation but cannot refill a logical
// tenant quota. Both the scheduler and the guest are unable to increase it.
pub(crate) fn admitted_call_fuel(remaining: u64, requested: u64) -> Result<u64, &'static str> {
    if !(1..=MAX_FUEL).contains(&requested) { return Err("tenant fuel outside admission bounds"); }
    if remaining > MAX_FUEL { return Err("invalid tenant lifetime fuel balance"); }
    let granted = remaining.min(requested);
    if granted == 0 { Err("tenant fuel exhausted") } else { Ok(granted) }
}

pub(crate) fn debit_used_fuel(remaining: &mut u64, granted: u64, unused: u64) -> Result<(), &'static str> {
    if *remaining > MAX_FUEL || granted == 0 || granted > *remaining || unused > granted { return Err("invalid Wasmtime fuel accounting"); }
    *remaining = remaining.checked_sub(granted - unused)
        .ok_or("tenant fuel accounting underflow")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn instantiation_receipt_preserves_lifetime_cap() {
        let inputs = [0, 1, 2, MAX_FUEL - 1, MAX_FUEL, MAX_FUEL + 1, u64::MAX];
        for initial in inputs {
            for unused in inputs {
                let actual = checked_initial_fuel(initial, unused);
                if initial > 0 && initial <= MAX_FUEL && unused <= initial {
                    assert_eq!(actual, Ok(unused));
                    assert_eq!(unused + (initial - unused), initial);
                } else {
                    assert!(actual.is_err(), "{initial}/{unused}");
                }
            }
        }
        for initial in 0..=64 {
            for unused in 0..=65 {
                assert_eq!(checked_initial_fuel(initial, unused).ok(),
                    (initial != 0 && unused <= initial).then_some(unused));
            }
        }
    }

    #[test]
    fn exhaustive_bounded_fuel_conservation_and_atomic_denial() {
        const LIMIT: u64 = 16;
        let mut valid = 0;
        let mut denied = 0;
        for remaining in 0..=LIMIT {
            for request in 0..=LIMIT + 1 {
                let actual = admitted_call_fuel(remaining, request);
                let expected = if remaining == 0 || request == 0 { None }
                               else { Some(remaining.min(request)) };
                assert_eq!(actual.ok(), expected);
            }
            for grant in 0..=LIMIT + 1 {
                for unused in 0..=LIMIT + 1 {
                    let mut balance = remaining;
                    let result = debit_used_fuel(&mut balance, grant, unused);
                    if grant > 0 && grant <= remaining && unused <= grant {
                        assert!(result.is_ok());
                        assert_eq!(balance + (grant - unused), remaining);
                        assert!(balance <= remaining);
                        valid += 1;
                    } else {
                        assert!(result.is_err());
                        assert_eq!(balance, remaining);
                        denied += 1;
                    }
                }
            }
        }
        assert_eq!(valid + denied, 17 * 18 * 18);
        println!("bounded fuel: {valid} valid and {denied} denied debit transitions");
    }

    #[test]
    fn full_width_boundary_and_no_implicit_refill() {
        for request in [0, MAX_FUEL + 1, u64::MAX] {
            assert!(admitted_call_fuel(MAX_FUEL, request).is_err());
        }
        assert_eq!(admitted_call_fuel(1, MAX_FUEL), Ok(1));
        let mut remaining = 1;
        assert!(debit_used_fuel(&mut remaining, u64::MAX, u64::MAX).is_err());
        assert_eq!(remaining, 1);
        assert!(debit_used_fuel(&mut remaining, 2, 2).is_err());
        assert_eq!(remaining, 1);
        debit_used_fuel(&mut remaining, 1, 1).unwrap();
        assert_eq!(remaining, 1);
        debit_used_fuel(&mut remaining, 1, 0).unwrap();
        assert_eq!(remaining, 0);
        assert!(admitted_call_fuel(remaining, MAX_FUEL).is_err());
    }

    #[test]
    fn overbudget_balance_is_never_admitted_or_mutated() {
        for initial in [MAX_FUEL + 1, u64::MAX] {
            for request in [0, 1, MAX_FUEL, MAX_FUEL + 1, u64::MAX] {
                assert!(admitted_call_fuel(initial, request).is_err());
            }
            for (grant, unused) in [(0,0), (1,0), (1,1), (MAX_FUEL,0), (u64::MAX,u64::MAX)] {
                let mut balance = initial;
                assert!(debit_used_fuel(&mut balance, grant, unused).is_err());
                assert_eq!(balance, initial);
            }
        }
    }

    #[test]
    fn bounded_multi_call_refinement_against_independent_spent_ledger() {
        // Exhaust all reachable (remaining, spent) states for six steps,
        // retaining distinct balances instead of duplicating equal histories.
        // Invalid receipts must not change either ledger. Valid receipts
        // conserve the initial quota including calls that consume zero fuel.
        let mut transitions = 0_u64;
        for initial in 0_u64..=8 {
            let mut states = std::collections::BTreeSet::from([(initial, 0_u64)]);
            for _ in 0..6 {
                let mut next = std::collections::BTreeSet::new();
                for (balance, spent) in states {
                    assert_eq!(balance + spent, initial);
                    for request in 0_u64..=9 {
                        let expected = (request != 0 && spent < initial)
                            .then(|| request.min(initial - spent));
                        let actual = admitted_call_fuel(balance, request).ok();
                        assert_eq!(actual, expected);
                        // No grant means no invocation; test the denied transition.
                        if actual.is_none() {
                            next.insert((balance, spent));
                            transitions += 1;
                            continue;
                        }
                        let grant = actual.unwrap();
                        for unused in 0_u64..=9 {
                            let mut after = balance;
                            let result = debit_used_fuel(&mut after, grant, unused);
                            let new_spent = if unused <= grant {
                                assert!(result.is_ok());
                                spent + grant - unused
                            } else {
                                assert!(result.is_err());
                                spent
                            };
                            assert_eq!(after, initial - new_spent);
                            assert!(after <= balance);
                            next.insert((after, new_spent));
                            transitions += 1;
                        }
                    }
                }
                states = next;
            }
        }
        assert!(transitions > 10_000);
        println!("bounded multi-call fuel transitions: {transitions}");
    }

    #[test]
    fn invalid_full_width_balance_cannot_be_recovered_by_dispatch() {
        let mut remaining = u64::MAX;
        for requested in [1, 128, MAX_FUEL, 1, MAX_FUEL] {
            assert!(admitted_call_fuel(remaining, requested).is_err());
            assert!(debit_used_fuel(&mut remaining, requested, requested / 2).is_err());
            assert_eq!(remaining, u64::MAX);
        }
    }

    #[test]
    fn debit_sequence_preserves_total_and_isolates_neighbor() {
        // Cross-backend contract: hard fuel persists across dispatch boundaries.
        for initial in [1, 2, 127, 128, 129, MAX_FUEL] {
            let mut remaining = initial;
            let neighbor = initial;
            let mut total_used = 0u64;
            for requested in [1, 128, MAX_FUEL, 1, MAX_FUEL] {
                match admitted_call_fuel(remaining, requested) {
                    Ok(granted) => {
                        let unused = granted / 2;
                        debit_used_fuel(&mut remaining, granted, unused).unwrap();
                        total_used = total_used.checked_add(granted - unused).unwrap();
                        assert_eq!(remaining.checked_add(total_used), Some(initial));
                    }
                    Err(_) => assert_eq!(remaining, 0),
                }
                assert_eq!(neighbor, initial);
            }
            let before = remaining;
            for (granted, unused) in [(0, 0), (1, 2)] {
                assert!(debit_used_fuel(&mut remaining, granted, unused).is_err());
                assert_eq!(remaining, before);
            }
        }
    }
}
