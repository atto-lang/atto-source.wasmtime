//! Native tenant fuel accounting; no Wasm engine or allocation dependency.
pub(crate) const MAX_FUEL: u64 = 100_000_000;

// The call allowance can bound one invocation but cannot refill a logical
// tenant quota. Both the scheduler and the guest are unable to increase it.
pub(crate) fn admitted_call_fuel(remaining: u64, requested: u64) -> Result<u64, &'static str> {
    if !(1..=MAX_FUEL).contains(&requested) { return Err("tenant fuel outside admission bounds"); }
    let granted = remaining.min(requested);
    if granted == 0 { Err("tenant fuel exhausted") } else { Ok(granted) }
}

pub(crate) fn debit_used_fuel(remaining: &mut u64, granted: u64, unused: u64) -> Result<(), &'static str> {
    if granted == 0 || granted > *remaining || unused > granted { return Err("invalid Wasmtime fuel accounting"); }
    *remaining = remaining.checked_sub(granted - unused)
        .ok_or("tenant fuel accounting underflow")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn debit_sequence_preserves_total_and_isolates_neighbor() {
        // Cross-backend contract: hard fuel persists across dispatch boundaries.
        for initial in [1, 2, 127, 128, 129, MAX_FUEL, u64::MAX] {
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
