#!/usr/bin/env python3
"""SQLite reference stress: restart/commit race and independent peer claims.
Local process/transaction tests only; no power-loss or external-effect guarantee.
"""
import concurrent.futures
import importlib.util
import pathlib
import sqlite3
import sys
import tempfile
import threading

sys.dont_write_bytecode = True
ROOT = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('reference', ROOT / 'durable_recovery_sqlite.py')
ref = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ref)


def require(ok, why):
    if not ok:
        raise RuntimeError(why)


def snapshot(path, key):
    with ref.tx(path) as c:
        return c.execute('SELECT owner,gen,committed FROM inbox WHERE id=?', (key,)).fetchone()


def round_trip(root, index):
    local, remote = root / 'local.db', root / 'remote.db'
    ref.setup(local, remote)
    owner = index % 2
    peer = 1 - owner
    for key in ('old', 'peer', 'conflict'):
        ref.submit(local, key, key + '-payload')
    require(ref.claim(local, 'old', owner, 1), 'initial old claim')
    require(ref.claim(local, 'peer', peer, 1), 'initial peer claim')
    require(not ref.commit(local, 'old', peer, 1), 'foreign owner accepted')
    # A serializable race: either commit wins before restart or restart fences it.
    gate = threading.Barrier(2, timeout=10)
    def commit_old():
        gate.wait()
        return ref.commit(local, 'old', owner, 1)
    def restart_owner():
        gate.wait()
        ref.restart(local, owner)
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        a = pool.submit(commit_old)
        b = pool.submit(restart_owner)
        won = a.result(timeout=25)
        b.result(timeout=25)
    require(snapshot(local, 'peer') == (peer, 1, 0), 'peer claim changed during restart')
    with ref.tx(local) as c:
        require(c.execute('SELECT gen FROM worker WHERE id=?', (owner,)).fetchone() == (2,), 'restart epoch not advanced')
    require(snapshot(local, 'old') == (None, None, int(won)), 'restart/commit linearization')
    require(ref.count(local, 'effect', 'old') == ref.count(local, 'outbox', 'old') == int(won), 'race conservation')
    require(not ref.commit(local, 'old', owner, 1), 'stale commit after restart')
    require(not ref.claim(local, 'conflict', owner, 1), 'stale claim after restart')
    if not won:
        require(ref.claim(local, 'old', owner, 2), 'reclaim after restart')
        require(not ref.commit(local, 'old', owner, 1), 'stale commit after reclaim')
        require(ref.commit(local, 'old', owner, 2), 'current commit after reclaim')
    require(ref.commit(local, 'peer', peer, 1), 'peer completion denied')
    # Independent concurrent delivery of both committed messages.
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(lambda i: ref.deliver(local, remote, ('old', 'peer')[i % 2]), range(16)))
    for key in ('old', 'peer'):
        require(ref.count(local, 'effect', key) == ref.count(remote, 'effect', key) == 1, 'effect multiplicity')
        require(ref.count(local, 'outbox', key) == 0, 'outbox did not drain')
    # A conflicting receiver payload must not acknowledge or delete the outbox.
    require(ref.claim(local, 'conflict', owner, 2), 'conflict claim')
    require(ref.commit(local, 'conflict', owner, 2), 'conflict commit')
    with ref.tx(remote) as c:
        c.execute('INSERT INTO effect VALUES (?,?)', ('conflict', 'foreign-payload'))
    try:
        ref.deliver(local, remote, 'conflict')
    except RuntimeError as e:
        require(str(e) == 'receiver identity conflict', 'wrong conflict diagnostic')
    else:
        raise RuntimeError('receiver conflict accepted')
    require(ref.count(local, 'outbox', 'conflict') == 1, 'conflict lost outbox')
    with ref.tx(remote) as c:
        require(c.execute('SELECT payload FROM effect WHERE id=?', ('conflict',)).fetchone() == ('foreign-payload',), 'conflict overwrote peer effect')
    for path in (local, remote):
        with sqlite3.connect(path) as c:
            require(c.execute('PRAGMA integrity_check').fetchall() == [('ok',)], 'SQLite integrity failure')
    return won


def main():
    wins = 0
    for i in range(16):
        with tempfile.TemporaryDirectory() as tmp:
            wins += int(round_trip(pathlib.Path(tmp), i))
    print(f'RACE_OUTCOMES commit_first={wins} restart_first={16-wins}')
    print('HANDOFF_PASS rounds=16 race_calls=32 delivery_calls=256 receiver_conflicts=16 integrity_checks=32 HOST_REFERENCE_ONLY')


if __name__ == '__main__':
    main()
