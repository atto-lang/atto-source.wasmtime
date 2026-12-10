"""Replay actual SMT text mutations; not Rust or Wasmtime source mutations."""
import pathlib
import subprocess

root = pathlib.Path(__file__).resolve().parents[1]
model = (root / "formal/DualOwnershipRetirementInduction.smt2").read_text()
expected = ["unsat"] * 8 + ["sat"] * 6

def run(text):
    p = subprocess.run(["z3", "-in", "-smt2"], input=text, text=True,
                       capture_output=True, check=True, timeout=60)
    if p.stderr or len(p.stdout.split()) != 14:
        raise RuntimeError("invalid solver transcript: " + p.stderr + p.stdout)
    return p.stdout.split()

if run(model) != expected:
    raise RuntimeError("baseline transcript mismatch")

cases = [
    ("omit_queue", "(define-fun empty () Bool (and (= q 0) (= e 0)))",
     "(define-fun empty () Bool (= e 0))", 3),
    ("omit_external", "(define-fun empty () Bool (and (= q 0) (= e 0)))",
     "(define-fun empty () Bool (= q 0))", 3),
    ("quiescing_admission", "(and (= p 1) (<= 0 a) (<= a 3))",
     "(and (> p 0) (<= 0 a) (<= a 3))", 2),
    ("idle_abort", "(and (> p 0) (= a 7) empty)",
     "(and (= p 2) (= a 7) empty)", 5),
    ("premature_fault_retirement", "(ite (= a 2) (ite empty 0 2)",
     "(ite (= a 2) 0", 4),
    ("cross_ledger_finish", "(ite (= a 5) (- 1) 0)",
     "(ite (or (= a 5) (= a 4)) (- 1) 0)", 6),
]
for name, before, after, index in cases:
    if model.count(before) != 1 or expected[index] != "unsat":
        raise RuntimeError("nonunique mutation or incorrect baseline: " + name)
    got = run(model.replace(before, after))
    if got[index] != "sat":
        raise RuntimeError("mutation survived: " + name)
    print(name, "query", index + 1, "UNSAT -> SAT")
print("DUAL_OWNERSHIP_SMT_MUTANTS_PASS baseline=14 mutated=84 controls=6")
