#!/usr/bin/env python3
"""Require real solver counterexamples to four altered lifecycle models."""
from pathlib import Path
import subprocess
import tempfile

model = Path(__file__).with_name("tenant-lifecycle.smt2").read_text(encoding="utf-8")
mutants = (
    ("unchecked-generation", "(distinct next-gen #xffffffffffffffff) setup-ok", "setup-ok", 0),
    ("ignore-identity", "(= handle-gen gen) identity-match", "(= handle-gen gen)", 2),
    ("ignore-drain", "authorized quiescing drained", "authorized quiescing", 5),
    ("keep-failed-invocation", "(or destroy (and invoke (not invocation-ok)))", "destroy", 4),
)

def solve(text, file):
    file.write_text(text, encoding="utf-8")
    result = subprocess.run(["z3", "-smt2", str(file)], check=True,
                            capture_output=True, text=True, timeout=30)
    if result.stderr.strip():
        raise SystemExit(result.stderr)
    tokens = result.stdout.split()
    if len(tokens) != 12 or any(t not in ("sat", "unsat") for t in tokens):
        raise SystemExit(f"Unexpected solver ledger: {tokens}")
    return tokens

with tempfile.TemporaryDirectory() as tmp:
    file = Path(tmp) / "mutant.smt2"
    if solve(model, file) != ["unsat"] * 7 + ["sat"] * 5:
        raise SystemExit("Baseline proof mismatch")
    for name, before, after, obligation in mutants:
        if model.count(before) != 1:
            raise SystemExit(f"Non-unique mutation target: {name}")
        results = solve(model.replace(before, after), file)
        if results[obligation] != "sat":
            raise SystemExit(f"Mutation escaped detection: {name}")
        print(f"{name}: counterexample for obligation {obligation + 1}")
print("TENANT_LIFECYCLE_MUTANTS=4/4")
