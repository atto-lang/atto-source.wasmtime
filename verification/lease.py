#!/usr/bin/env python3
"""Serialized SQLite lease reference, trusted logical clock; not production runtime."""
import concurrent.futures as futures
import os
import pathlib
import signal
import sqlite3
import subprocess
import sys
import tempfile
import threading
from contextlib import contextmanager

MAX = (1 << 63) - 1


def require(ok, why):
    if not ok:
        raise RuntimeError(why)


@contextmanager
def tx(path):
    c = sqlite3.connect(path, isolation_level=None, timeout=10)
    try:
        c.execute('PRAGMA synchronous=FULL')
        c.execute('BEGIN IMMEDIATE')
        yield c
        c.execute('COMMIT')
    except BaseException:
        if c.in_transaction:
            c.execute('ROLLBACK')
        raise
    finally:
        c.close()


def setup(path):
    with tx(path) as c:
        c.execute('CREATE TABLE clock (tick INTEGER NOT NULL CHECK(tick>=0))')
        c.execute('INSERT INTO clock VALUES (0)')
        c.execute('CREATE TABLE job (id INTEGER PRIMARY KEY, owner INTEGER, epoch INTEGER NOT NULL DEFAULT 0 CHECK(epoch>=0), deadline INTEGER, done INTEGER NOT NULL DEFAULT 0 CHECK(done IN (0,1)), CHECK((owner IS NULL)=(deadline IS NULL)))')
        c.execute('CREATE TABLE effect (id INTEGER PRIMARY KEY, epoch INTEGER NOT NULL)')
        c.execute('INSERT INTO job(id) VALUES (0),(1)')


def advance(path, tick):
    require(type(tick) is int and 0 <= tick <= MAX, 'invalid clock')
    with tx(path) as c:
        return c.execute('UPDATE clock SET tick=? WHERE tick<=?', (tick,tick)).rowcount == 1


def claim(path, key, worker, ttl, fault='none'):
    require(type(worker) is int and worker in (0,1), 'invalid worker')
    require(type(ttl) is int and 0 < ttl <= MAX, 'invalid ttl')
    with tx(path) as c:
        now = c.execute('SELECT tick FROM clock').fetchone()[0]
        if ttl > MAX-now:
            return None
        row = c.execute('UPDATE job SET owner=?, epoch=epoch+1, deadline=? WHERE id=? AND done=0 AND epoch<? AND (owner IS NULL OR deadline<=?) RETURNING epoch', (worker,now+ttl,key,MAX,now)).fetchone()
        if row and fault == 'before':
            os.kill(os.getpid(),signal.SIGKILL)
    if row and fault == 'after':
        os.kill(os.getpid(),signal.SIGKILL)
    return row[0] if row else None


def complete(path, key, worker, epoch, fault='none'):
    with tx(path) as c:
        now = c.execute('SELECT tick FROM clock').fetchone()[0]
        ok = c.execute('UPDATE job SET done=1,owner=NULL,deadline=NULL WHERE id=? AND owner=? AND epoch=? AND done=0 AND deadline>?', (key,worker,epoch,now)).rowcount == 1
        if ok:
            c.execute('INSERT INTO effect VALUES (?,?)', (key,epoch))
            if fault == 'before':
                os.kill(os.getpid(),signal.SIGKILL)
    if ok and fault == 'after':
        os.kill(os.getpid(),signal.SIGKILL)
    return ok


def snapshot(path):
    with tx(path) as c:
        return (c.execute('SELECT tick FROM clock').fetchone()[0], c.execute('SELECT * FROM job ORDER BY id').fetchall(), c.execute('SELECT * FROM effect ORDER BY id').fetchall())


def killed(path, op, fault):
    p = subprocess.run([sys.executable, __file__, 'child', str(path), op, fault], capture_output=True, timeout=20)
    require(p.returncode == -signal.SIGKILL and not p.stderr, ('kill boundary',p.returncode,p.stderr))


def main():
    with tempfile.TemporaryDirectory() as tmp:
        p=pathlib.Path(tmp)/'lease.db'; setup(p)
        require(claim(p,0,0,5)==1 and advance(p,5),'boundary setup')
        before=snapshot(p)
        require(not complete(p,0,0,1) and snapshot(p)==before,'deadline equality accepted')
        require(claim(p,0,0,5)==2,'same owner reclaim')
        require(not complete(p,0,0,1),'same owner stale token')
        require(complete(p,0,0,2),'same owner current token')
    wins = 0
    for i in range(32):
        with tempfile.TemporaryDirectory() as tmp:
            p = pathlib.Path(tmp)/'lease.db'
            setup(p)
            require(claim(p,0,0,5)==1 and claim(p,1,1,10)==1,'initial lease')
            require(advance(p,4),'advance')
            before = snapshot(p)
            require(claim(p,0,1,5) is None,'early reclaim')
            require(not complete(p,0,1,1),'foreign completion')
            require(not advance(p,3) and snapshot(p)==before,'clock regression or denial changed state')
            gate = threading.Barrier(2, timeout=10)
            def expiry():
                gate.wait()
                require(advance(p,5),'expiry')
            def finish():
                gate.wait()
                return complete(p,0,0,1)
            with futures.ThreadPoolExecutor(max_workers=2) as pool:
                a,b = pool.submit(expiry),pool.submit(finish)
                a.result(timeout=20)
                won = b.result(timeout=20)
            wins += int(won)
            require(snapshot(p)[1][1]==(1,1,1,10,0),'peer lease changed')
            require(not complete(p,0,0,1),'expired or repeated completion')
            if not won:
                require(claim(p,0,1,5)==2,'reclaim at deadline')
                require(not complete(p,0,0,1) and not complete(p,0,1,1),'stale token accepted')
                require(complete(p,0,1,2),'current completion')
            require(complete(p,1,1,1),'peer completion')
            require(len(snapshot(p)[2])==2,'effect multiplicity')
            require(advance(p,MAX),'max tick')
            require(claim(p,0,0,1) is None,'deadline overflow')
            with sqlite3.connect(p) as c:
                require(c.execute('PRAGMA integrity_check').fetchall()==[('ok',)],'integrity')
    for op in ('claim','complete'):
        for fault in ('before','after'):
            with tempfile.TemporaryDirectory() as tmp:
                p=pathlib.Path(tmp)/'lease.db'; setup(p)
                if op=='complete':
                    require(claim(p,0,0,5)==1,'prepare kill')
                before=snapshot(p)
                killed(p,op,fault)
                if fault=='before':
                    require(snapshot(p)==before,'precommit crash changed state')
                else:
                    expected=(0,0,1,5,0) if op=='claim' else (0,None,1,None,1)
                    require(snapshot(p)[1][0]==expected,'postcommit crash lost state')
                if op=='claim':
                    require(advance(p,5),'recover time')
                    require(claim(p,0,1,5)==(2 if fault=='after' else 1),'claim crash recovery')
                else:
                    require(complete(p,0,0,1)==(fault=='before'),'complete crash recovery')
                    require(snapshot(p)[2]==[(0,1)],'crash duplicate effect')
    with tempfile.TemporaryDirectory() as tmp:
        p=pathlib.Path(tmp)/'lease.db'; setup(p)
        with tx(p) as c:
            c.execute('UPDATE job SET epoch=? WHERE id=0',(MAX,))
        before=snapshot(p)
        require(claim(p,0,0,1) is None and snapshot(p)==before,'epoch exhaustion')
        require(advance(p,MAX),'clock max')
        before=snapshot(p)
        require(claim(p,1,0,1) is None and snapshot(p)==before,'deadline overflow on free job')
    print(f'RACE_OUTCOMES completion_first={wins} expiry_first={32-wins}')
    print('LEASE_PASS rounds=32 race_calls=64 kill_boundaries=4 integrity_checks=32 HOST_REFERENCE_ONLY')


if __name__=='__main__':
    if len(sys.argv)>1:
        _,_,path,op,fault=sys.argv
        if op=='claim':
            claim(path,0,0,5,fault)
        else:
            complete(path,0,0,1,fault)
    else:
        main()
