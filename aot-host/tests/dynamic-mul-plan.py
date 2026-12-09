#!/usr/bin/env python3
"""Generate shared Atto source candidates, never execution evidence."""
import hashlib
import json
import sys
from pathlib import Path

MIN, MAX = -(1 << 63), (1 << 63) - 1
EDGES = [MIN, MIN + 1, -3037000500, -3037000499, -2, -1, 0, 1, 2,
         3037000499, 3037000500, MAX - 1, MAX]


def inventory():
    rows = []
    for a in EDGES:
        for b in EDGES:
            p = a * b
            source = ('fnc multiply(int a, int b): int { return a * b; }\n'
                      f'pub fnc main(): int {{ return multiply({a}, {b}); }}\n')
            rows.append({'id': f'{len(rows):03}', 'a': str(a), 'b': str(b),
                         'expected': str(p) if MIN <= p <= MAX else None,
                         'source': source, 'sha256': hashlib.sha256(source.encode()).hexdigest()})
    assert len(rows) == 169 and len({r['sha256'] for r in rows}) == 169
    assert sum(r['expected'] is not None for r in rows) == 99
    return rows


def main():
    rows = inventory()
    if len(sys.argv) != 2:
        raise SystemExit('expected --inventory or fresh plan directory')
    if sys.argv[1] == '--inventory':
        print('PLAN_ONLY cases=169 values=99 overflows=70 compiler=NOT_EXECUTED')
        return
    root = Path(sys.argv[1])
    root.mkdir(exist_ok=False)
    for row in rows:
        (root / (row['id'] + '.atto')).write_bytes(row['source'].encode())
    (root / 'plan.json').write_text(json.dumps(rows, indent=2) + '\n')


if __name__ == '__main__':
    main()
