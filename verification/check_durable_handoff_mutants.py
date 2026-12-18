#!/usr/bin/env python3
"""Require targeted failures against disposable SQLite reference mutations."""
import hashlib
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent
SOURCE = ROOT / 'durable_recovery_sqlite.py'
PIN = 'bb1dfe570b7f9e5e7bd9439dc4a7e6199cb70d13'
MUTANTS = (
    ('peer-revocation', 'WHERE owner=? AND committed=0', 'WHERE ? IS NOT NULL AND committed=0', 'peer claim changed during restart'),
    ('epoch-not-advanced', 'SET gen=gen+1 WHERE id=?', 'SET gen=gen WHERE id=?', 'restart epoch not advanced'),
    ('receiver-conflict-ignored', "        require(c.execute('SELECT payload FROM effect WHERE id=?',(key,)).fetchone()==row, 'receiver identity conflict')", '        pass', 'receiver conflict accepted'),
)


def require(ok, why):
    if not ok:
        raise RuntimeError(why)


def main():
    raw = SOURCE.read_bytes()
    require(hashlib.sha1(b'blob ' + str(len(raw)).encode() + b'\0' + raw).hexdigest() == PIN, 'source identity')
    source = raw.decode()
    for label, old, new, diagnostic in MUTANTS:
        require(source.count(old) == 1 and old != new, 'mutation anchor ' + label)
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            (root / SOURCE.name).write_text(source.replace(old, new, 1))
            test = root / 'durable_recovery_handoff.py'
            shutil.copyfile(ROOT / test.name, test)
            result = subprocess.run([sys.executable, '-I', str(test)], capture_output=True, text=True, timeout=90)
            require(result.returncode != 0 and ('RuntimeError: ' + diagnostic) in result.stderr,
                    (label, result.returncode, result.stderr))
            print('HANDOFF_MUTANT_DETECTED', label)
    require(SOURCE.read_bytes() == raw, 'source changed')
    print('HANDOFF_MUTATION_PASS 3/3')


if __name__ == '__main__':
    main()
