#!/usr/bin/env python3
"""Strict replay of actual SQLite and abstract lease mutations."""
import hashlib
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]


def require(ok, why):
    if not ok:
        raise RuntimeError(why)


def pinned(path, expected):
    data = path.read_bytes()
    require(hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()==expected, 'blob mismatch')
    return data.decode('utf-8')


def solve(path):
    r = subprocess.run(['z3','-smt2',str(path)],capture_output=True,text=True,timeout=60)
    rows = r.stdout.splitlines()
    require(r.returncode==0 and not r.stderr and len(rows)==11 and all(x in ('sat','unsat') for x in rows),'invalid solver transcript')
    return rows


def main():
    src = pinned(ROOT/'verification/lease.py','e05fcc196cc60d99d540af46e2801b6a34b7a46f')
    model = ROOT/'formal/LeaseDeadline.smt2'
    smt = pinned(model,'99a67495905af288eb79cc62c0fc7a77e1e2dbfc')
    require(solve(model)==['unsat']*8+['sat']*3,'baseline proof')
    actual = [('early-reclaim','deadline<=?','deadline>=?','early reclaim'),('late-completion','deadline>?','deadline>=?','deadline equality accepted'),('ignore-epoch','AND epoch=? AND done=0','AND ? IS NOT NULL AND done=0','same owner stale token'),('regress-clock','WHERE tick<=?','WHERE ? IS NOT NULL','clock regression or denial changed state'),('ignore-owner','AND owner=? AND epoch=?','AND ? IS NOT NULL AND epoch=?','foreign completion')]
    symbolic = [('early','(<= deadline now))))','(>= deadline now))))',0),('late','(> deadline now)))','(>= deadline now)))',1),('token','(= token epoch)','true',2),('owner','(= owner worker)','true',3),('overflow','(<= ttl (- max now))','true',4)]
    with tempfile.TemporaryDirectory() as d:
        root = pathlib.Path(d)
        for name,old,new,why in actual:
            require(src.count(old)==1 and old!=new,'implementation mutation anchor')
            f=root/'lease.py'; f.write_text(src.replace(old,new,1))
            r=subprocess.run([sys.executable,'-I',str(f)],capture_output=True,text=True,timeout=60)
            require(r.returncode!=0 and ('RuntimeError: '+why) in r.stderr,(name,r.stderr))
            print('IMPLEMENTATION_MUTANT_DETECTED',name)
        for name,old,new,i in symbolic:
            require(smt.count(old)==1 and old!=new,'model mutation anchor')
            f=root/'mutant.smt2'; f.write_text(smt.replace(old,new,1))
            require(solve(f)[i]=='sat','model mutation survived '+name)
            print('MODEL_MUTANT_DETECTED',name)
    print('LEASE_REPLAY_PASS implementation_mutants=5 model_mutants=5 solver_statuses=66 ABSTRACT_AND_HOST_REFERENCE_ONLY')


if __name__=='__main__':
    main()
