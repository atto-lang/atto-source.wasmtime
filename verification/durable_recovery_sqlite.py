#!/usr/bin/env python3
"""Transactional reference, not production actor runtime or power-loss proof."""
import concurrent.futures
import os
import pathlib
import signal
import sqlite3
import subprocess
import sys
import tempfile
from contextlib import contextmanager


def require(ok, msg):
    if not ok:
        raise RuntimeError(msg)


@contextmanager
def tx(path):
    c = sqlite3.connect(path, isolation_level=None, timeout=15)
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


def setup(local, remote):
    with tx(local) as c:
        c.execute('CREATE TABLE worker (id INTEGER PRIMARY KEY, gen INTEGER NOT NULL, live INTEGER NOT NULL)')
        c.execute('INSERT INTO worker VALUES (0,1,1),(1,1,1)')
        c.execute('CREATE TABLE inbox (id TEXT PRIMARY KEY, payload TEXT NOT NULL, owner INTEGER, gen INTEGER, committed INTEGER NOT NULL DEFAULT 0)')
        c.execute('CREATE TABLE effect (id TEXT PRIMARY KEY, payload TEXT NOT NULL)')
        c.execute('CREATE TABLE outbox (id TEXT PRIMARY KEY, payload TEXT NOT NULL)')
    with tx(remote) as c:
        c.execute('CREATE TABLE effect (id TEXT PRIMARY KEY, payload TEXT NOT NULL)')


def submit(path, key, payload):
    with tx(path) as c:
        c.execute('INSERT OR IGNORE INTO inbox (id,payload) VALUES (?,?)', (key,payload))
        require(c.execute('SELECT payload FROM inbox WHERE id=?',(key,)).fetchone()==(payload,), 'identity conflict')


def claim(path, key, worker, gen):
    with tx(path) as c:
        return c.execute('UPDATE inbox SET owner=?,gen=? WHERE id=? AND owner IS NULL AND committed=0 AND EXISTS (SELECT 1 FROM worker WHERE id=? AND gen=? AND live=1)', (worker,gen,key,worker,gen)).rowcount==1


def restart(path, worker):
    with tx(path) as c:
        require(c.execute('UPDATE worker SET gen=gen+1 WHERE id=? AND gen<9223372036854775807',(worker,)).rowcount==1, 'generation exhausted')
        c.execute('UPDATE inbox SET owner=NULL,gen=NULL WHERE owner=? AND committed=0',(worker,))


def die():
    os.kill(os.getpid(),signal.SIGKILL)


def commit(path, key, worker, gen, crash='none'):
    with tx(path) as c:
        n=c.execute('UPDATE inbox SET committed=1,owner=NULL,gen=NULL WHERE id=? AND owner=? AND gen=? AND committed=0 AND EXISTS (SELECT 1 FROM worker WHERE id=? AND gen=? AND live=1)',(key,worker,gen,worker,gen)).rowcount
        if not n:
            return False
        c.execute('INSERT INTO effect SELECT id,payload FROM inbox WHERE id=?',(key,))
        c.execute('INSERT INTO outbox SELECT id,payload FROM inbox WHERE id=?',(key,))
        if crash=='before':
            die()
    if crash=='after':
        die()
    return True


def deliver(local, remote, key, crash='none'):
    with tx(local) as c:
        row=c.execute('SELECT payload FROM outbox WHERE id=?',(key,)).fetchone()
    if row is None:
        return False
    with tx(remote) as c:
        c.execute('INSERT OR IGNORE INTO effect VALUES (?,?)',(key,row[0]))
        require(c.execute('SELECT payload FROM effect WHERE id=?',(key,)).fetchone()==row, 'receiver identity conflict')
        if crash=='before':
            die()
    if crash=='after':
        die()
    # Trusted acknowledgment only after durable receiver commit.
    with tx(local) as c:
        c.execute('DELETE FROM outbox WHERE id=? AND payload=?',(key,row[0]))
        if crash=='ack-before':
            die()
    if crash=='ack-after':
        die()
    return True


def count(path, table, key):
    require(table in ('effect','outbox'), 'invalid table')
    with tx(path) as c:
        return c.execute('SELECT count(*) FROM '+table+' WHERE id=?',(key,)).fetchone()[0]


def child(mode, local, remote, key, crash):
    if mode=='commit':
        commit(local,key,0,1,crash)
    else:
        deliver(local,remote,key,crash)


def killed(mode, local, remote, key, crash):
    p=subprocess.run([sys.executable,__file__,'child',mode,str(local),str(remote),key,crash],capture_output=True,timeout=20)
    require(p.returncode==-signal.SIGKILL,(mode,crash,p.returncode,p.stderr))


def main():
    with tempfile.TemporaryDirectory() as tmp:
        local=pathlib.Path(tmp)/'local.db'; remote=pathlib.Path(tmp)/'remote.db'
        setup(local,remote)
        for key in ('local-before','local-after','remote-before','remote-after','ack-before','ack-after','handoff','race','same-worker'):
            submit(local,key,'value'); submit(local,key,'value')
        try:
            submit(local,'race','different')
        except RuntimeError as e:
            require(str(e)=='identity conflict',str(e))
        else:
            raise RuntimeError('conflicting identity accepted')
        for mode in ('before','after'):
            key='local-'+mode; require(claim(local,key,0,1),'claim')
            killed('commit',local,remote,key,mode)
            expected=int(mode=='after')
            require(count(local,'effect',key)==count(local,'outbox',key)==expected,'atomic local commit')
            require(commit(local,key,0,1)==(not expected),'commit replay')
            require(count(local,'effect',key)==count(local,'outbox',key)==1,'local conservation')
        for mode in ('before','after','ack-before','ack-after'):
            key='remote-'+mode if mode in ('before','after') else mode
            require(claim(local,key,0,1) and commit(local,key,0,1),'prepare delivery')
            killed('deliver',local,remote,key,mode)
            require(count(remote,'effect',key)==int(mode!='before'),'receiver durability')
            require(count(local,'outbox',key)==int(mode!='ack-after'),'outbox durability')
            require(deliver(local,remote,key)==(mode!='ack-after'),'delivery replay')
            require(count(remote,'effect',key)==1 and count(local,'outbox',key)==0,'exact effect and drain')
        require(claim(local,'handoff',0,1),'initial owner')
        require(not commit(local,'handoff',1,1),'cross-worker same epoch')
        require(claim(local,'same-worker',0,1),'same worker initial claim')
        restart(local,0)
        require(claim(local,'same-worker',0,2),'same worker reclaimed')
        require(not commit(local,'same-worker',0,1),'same worker stale epoch')
        require(commit(local,'same-worker',0,2),'same worker current epoch')
        require(claim(local,'handoff',1,1),'handoff claim')
        require(not commit(local,'handoff',0,1) and not commit(local,'handoff',0,2),'stale or wrong owner')
        require(commit(local,'handoff',1,1),'new owner commit')
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            wins=list(pool.map(lambda i:claim(local,'race',i%2,2 if i%2==0 else 1),range(16)))
        require(sum(wins)==1,'competing claims')
        with tx(local) as c:
            worker,gen=c.execute('SELECT owner,gen FROM inbox WHERE id=?',('race',)).fetchone()
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            wins=list(pool.map(lambda _:commit(local,'race',worker,gen),range(16)))
        require(sum(wins)==1 and count(local,'effect','race')==1,'competing commits')
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            list(pool.map(lambda _:deliver(local,remote,'race'),range(16)))
        require(count(remote,'effect','race')==1 and count(local,'outbox','race')==0,'competing delivery')
        with tx(local) as c:
            c.execute('UPDATE worker SET gen=9223372036854775807 WHERE id=0')
        try:
            restart(local,0)
        except RuntimeError as e:
            require(str(e)=='generation exhausted',str(e))
        else:
            raise RuntimeError('generation wrapped')
        with tx(local) as c:
            require(c.execute('SELECT gen FROM worker WHERE id=0').fetchone()==(9223372036854775807,), 'generation changed at exhaustion')
    print('PASS: six SIGKILL boundaries; 16 claim, commit, delivery contenders each; replay, identity conflict, fenced handoff, same-worker epoch, cross-worker epoch, signed generation exhaustion; SQLite',sqlite3.sqlite_version)


if __name__=='__main__':
    if len(sys.argv)>1:
        child(*sys.argv[2:])
    else:
        main()
