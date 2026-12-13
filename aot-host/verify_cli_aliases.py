#!/usr/bin/env python3
"""Check names against the ordinary, disabled execution profile only."""
import pathlib
import subprocess
import sys

def observe(exe, args):
    result = subprocess.run([str(exe), *args], capture_output=True, timeout=20, check=False)
    if result.returncode <= 0:
        raise RuntimeError("expected normal nonzero refusal")
    return result.returncode, result.stdout, result.stderr

def main():
    build, run = (pathlib.Path(p).resolve(strict=True) for p in sys.argv[1:])
    for directory, old, new, reason in [
        (build, "oreslang-aot-build", "atto-aot-build", b"usage: precompile"),
        (run, "oreslang-aot-run", "atto-aot-run", b"AOT execution is disabled"),
    ]:
        for args in [[], ["--help"], ["--version"]]:
            a, b = observe(directory / old, args), observe(directory / new, args)
            if a != b or reason not in a[2]:
                raise RuntimeError(f"unexpected refusal {old} {args!r}")
    print("6/6 host alias refusal observations match")

if __name__ == "__main__":
    main()
