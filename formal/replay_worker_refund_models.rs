//! Shared, fail-closed replay for two unchanged abstract conformance models.
use std::{fs, io::Write, process::{Command, Stdio}};
struct Mutation { name: &'static str, old: &'static str, new: &'static str, queries: &'static [usize] }
struct Spec { key: &'static str, model: &'static str, hash: &'static str, expected: &'static [&'static str], first_only: bool, mutations: &'static [Mutation] }
const SPECS: &[Spec] = &[
    Spec { key: "worker", model: "formal/WorkerSlotIdentityInductionV1.smt2", hash: "0531ec365c73c19afda5734fa87637e327e2eba2", expected: &["unsat", "unsat", "unsat", "unsat", "unsat", "unsat", "unsat", "unsat", "unsat", "unsat", "sat", "sat", "sat", "sat", "sat"], first_only: false, mutations: &[Mutation { name: "wrong-slot", old: "(and (= issuer slot) (= presented gen))", new: "(= presented gen)", queries: &[6] },
        Mutation { name: "stale-generation", old: "(and (= issuer slot) (= presented gen))", new: "(= issuer slot)", queries: &[7] },
        Mutation { name: "early-refund", old: "(ite cancel 2 (ite retire 0 phase))", new: "(ite cancel 0 (ite retire 0 phase))", queries: &[3] },
        Mutation { name: "omit-capacity", old: "(< (used phase) cap)", new: "true", queries: &[2] },
        Mutation { name: "omit-exhaustion", old: "(< gen maxgen)", new: "true", queries: &[9] }] },
    Spec { key: "refund", model: "formal/RefundDurableReceipt.smt2", hash: "1e1b4e6ab709061ad08e10b465edcdd35c63da7e", expected: &["unsat", "unsat", "unsat", "unsat", "unsat", "unsat", "unsat", "unsat", "sat", "sat", "sat"], first_only: false, mutations: &[Mutation { name: "duplicate-refund", old: "(not receipt)))", new: "true))", queries: &[3] },
        Mutation { name: "split-receipt", old: "(or receipt apply)", new: "receipt", queries: &[2] },
        Mutation { name: "premature-ack", old: "(and (= op 1) auth receipt)", new: "(and (= op 1) auth)", queries: &[5] },
        Mutation { name: "refund-on-fault", old: "(not pre-fault)", new: "true", queries: &[4] }] },
];
fn rows<'a>(out: &'a [u8], err: &[u8], ok: bool) -> Result<Vec<&'a str>, &'static str> {
    if !ok || !err.is_empty() { return Err("solver exit or diagnostics"); }
    Ok(std::str::from_utf8(out).map_err(|_| "invalid UTF-8")?.lines().collect())
}
fn validate<'a>(out: &'a [u8], err: &[u8], ok: bool, expected: &[&str], baseline: bool) -> Result<Vec<&'a str>, &'static str> {
    let v = rows(out, err, ok)?;
    if v.len() != expected.len() { return Err("transcript length"); }
    for (actual, want) in v.iter().zip(expected) {
        if baseline || !matches!(*want, "sat" | "unsat") {
            if actual != want { return Err("transcript mismatch"); }
        } else if !matches!(*actual, "sat" | "unsat") { return Err("unknown solver status"); }
    }
    Ok(v)
}
fn change(source: &str, old: &str, new: &str, first_only: bool) -> Result<String, &'static str> {
    if old.is_empty() || old == new { return Err("no-op mutation"); }
    let n = source.matches(old).count();
    if n == 0 || (!first_only && n != 1) { return Err("mutation site count"); }
    Ok(source.replacen(old, new, 1))
}
fn solve(source: &str, spec: &Spec, baseline: bool) -> Vec<String> {
    let mut child = Command::new("timeout").args(["--kill-after=5s", "60s", "z3", "-in", "-smt2"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("start Z3");
    let written = child.stdin.take().expect("stdin").write_all(source.as_bytes());
    let out = child.wait_with_output().expect("collect Z3");
    written.expect("write model");
    validate(&out.stdout, &out.stderr, out.status.success(), spec.expected, baseline)
        .expect("reject invalid solver transcript").into_iter().map(str::to_owned).collect()
}
fn replay(s: &Spec) {
    let hash = Command::new("git").args(["hash-object", s.model]).output().expect("git hash-object");
    assert!(hash.status.success() && hash.stderr.is_empty());
    assert_eq!(std::str::from_utf8(&hash.stdout).expect("hash UTF-8").trim_end(), s.hash);
    let source = fs::read_to_string(s.model).expect("read exact model");
    let base = solve(&source, s, true);
    for m in s.mutations {
        let changed = change(&source, m.old, m.new, s.first_only).expect("mutation target");
        let result = solve(&changed, s, false);
        assert!(!m.queries.is_empty());
        for &query in m.queries {
            assert!((1..=base.len()).contains(&query));
            assert_eq!(base[query-1], "unsat", "baseline {}", m.name);
            assert_eq!(result[query-1], "sat", "undetected {}", m.name);
        }
        println!("MUTANT_DETECTED {} {} {:?}", s.key, m.name, m.queries);
    }
    let u = s.expected.iter().filter(|&&x| x=="unsat").count();
    let sat = s.expected.iter().filter(|&&x| x=="sat").count();
    println!("PROOF_REPLAY_PASS {} UNSAT={} SAT={} MUTANTS={} ABSTRACT_ONLY",s.key,u,sat,s.mutations.len());
}
fn main() {
    let key = std::env::args().nth(1).expect("model key");
    assert_eq!(std::env::args().count(), 2, "one model key");
    replay(SPECS.iter().find(|s| s.key == key).expect("unknown model key"));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn baseline() { assert!(validate(b"label\nunsat\nsat\n",b"",true,&["label","unsat","sat"],true).is_ok()); }
    #[test] fn mutant() { assert!(validate(b"label\nsat\nunsat\n",b"",true,&["label","unsat","sat"],false).is_ok()); }
    #[test] fn invalid_transcripts() {
        let expected = ["label","unsat","sat"];
        for bad in [b"wrong\nunsat\nsat\n".as_slice(), b"label\nunknown\nsat\n",b"label\nunsat\n",b"label\nunsat\nsat\nsat\n", &[255]] {
            assert!(validate(bad,b"",true,&expected,false).is_err());
        }
        assert!(validate(b"label\nsat\nsat\n",b"",true,&expected,true).is_err());
        assert!(validate(b"label\nunsat\nsat\n",b"warning",true,&expected,true).is_err());
        assert!(validate(b"label\nunsat\nsat\n",b"",false,&expected,true).is_err());
    }
    #[test] fn sites() {
        assert_eq!(change("a a","a","b",true),Ok("b a".to_owned()));
        assert!(change("a a","a","b",false).is_err());
        assert!(change("a","z","b",false).is_err());
        assert!(change("a","a","a",false).is_err());
        assert!(change("a","","b",false).is_err());
    }
    #[test] fn census() {
        assert_eq!(SPECS.len(),2);
        assert_eq!(SPECS.iter().map(|s|s.mutations.len()).sum::<usize>(),9);
        for s in SPECS { for m in s.mutations { for &n in m.queries { assert_eq!(s.expected[n-1],"unsat"); } } }
    }
}
