//! Trusted local fixture execution only, not production AOT admission.
use std::{env, error::Error, fs};
use wasmtime::{Config, Engine, Instance, Module, Store};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 1 {
        return Err("expected exactly one locally compiled fixture".into());
    }
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config)?;
    let module = Module::from_binary(&engine, &fs::read(&args[0])?)?;
    assert!(module.imports().next().is_none());
    let mut store = Store::new(&engine, ());
    store.set_fuel(4_000_000_000)?;
    let instance = Instance::new(&mut store, &module, &[])?;
    let step = instance.get_typed_func::<(i32, i32), i32>(&mut store, "actor_terminal_drain_step")?;
    let refund = instance.get_typed_func::<i32, i32>(&mut store, "actor_terminal_drain_refundable")?;
    let words: [&[i32]; 3] = [&[0, 1, 3, 4], &[0, 1, 3, 5], &[0, 2]];
    let domain = [0, 1, 2, 3, 4, 5, 255];
    let (mut histories, mut steps, mut terminal, mut refunds) = (0usize, 0usize, 0usize, 0usize);
    for length in 0..=7u32 {
        for mut code in 0..domain.len().pow(length) {
            let mut phase = 0;
            let mut accepted = [0; 4];
            let mut used = 0usize;
            for _ in 0..length {
                let event = domain[code % domain.len()];
                code /= domain.len();
                let admit = words.iter().any(|w| {
                    w.len() > used && w.starts_with(&accepted[..used]) && w[used] == event
                });
                let target = step.call(&mut store, (phase, event))?;
                assert_eq!(target != -1, admit);
                if admit {
                    accepted[used] = event;
                    used += 1;
                    phase = target;
                }
                let expected = match &accepted[..used] {
                    [] => 0,
                    [0] => 1,
                    [0, 1] => 2,
                    [0, 1, 3] => 3,
                    [0, 1, 3, 4] => 4,
                    [0, 2] | [0, 1, 3, 5] => 5,
                    _ => panic!("invalid accepted prefix"),
                };
                assert_eq!(phase, expected);
                assert_eq!(refund.call(&mut store, phase)?, if expected == 4 { 1 } else { 0 });
                steps += 1;
            }
            histories += 1;
            terminal += usize::from(matches!(phase, 4 | 5));
            refunds += usize::from(refund.call(&mut store, phase)? == 1);
        }
    }
    assert_eq!((histories, steps, terminal, refunds), (960800, 6565468, 208149, 7422));
    println!("PASS WASMTIME_DRAIN_HISTORY histories={histories} steps={steps} terminal={terminal} refunds={refunds}");
    Ok(())
}
