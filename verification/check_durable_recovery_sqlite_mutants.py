#!/usr/bin/env python3
"""Execute deliberate changes to the SQLite reference; require precise failures."""
import hashlib
import pathlib
import subprocess
import sys
import tempfile

SOURCE = pathlib.Path(__file__).with_name('durable_recovery_sqlite.py')
PIN = 'bb1dfe570b7f9e5e7bd9439dc4a7e6199cb70d13'


def require(ok, msg):
    if not ok:
        raise RuntimeError(msg)


def main():
    raw = SOURCE.read_bytes()
    require(hashlib.sha1(b'blob '+str(len(raw)).encode()+b'\0'+raw).hexdigest()==PIN,'source hash mismatch')
    src=raw.decode()
    mutations=[
        ('outbox omitted', "        c.execute('INSERT INTO outbox SELECT id,payload FROM inbox WHERE id=?',(key,))", '        pass', 'local conservation'),
        ('claim overwrite', ' AND owner IS NULL AND committed=0', ' AND committed=0', 'competing claims'),
        ('wrong worker commit', ' AND owner=? AND gen=? AND committed=0', ' AND ? IS NOT NULL AND gen=? AND committed=0', 'cross-worker same epoch'),
        ('sender identity conflict ignored', "        require(c.execute('SELECT payload FROM inbox WHERE id=?',(key,)).fetchone()==(payload,), 'identity conflict')", '        pass', 'conflicting identity accepted'),
        ('receiver dedup removed', "    with tx(remote) as c:\n        c.execute('CREATE TABLE effect (id TEXT PRIMARY KEY, payload TEXT NOT NULL)')", "    with tx(remote) as c:\n        c.execute('CREATE TABLE effect (id TEXT, payload TEXT NOT NULL)')", 'exact effect and drain'),
        ('generation exhaustion removed', ' AND gen<9223372036854775807', '', 'generation wrapped'),
    ]
    with tempfile.TemporaryDirectory() as tmp:
        for name,old,new,expected in mutations:
            require(src.count(old)==1 and old!=new,('mutation anchor',name))
            p=pathlib.Path(tmp)/'mutant.py'; p.write_text(src.replace(old,new,1))
            result=subprocess.run([sys.executable,str(p)],capture_output=True,text=True,timeout=60)
            require(result.returncode!=0 and ('RuntimeError: '+expected) in result.stderr,(name,result.returncode,result.stderr))
            print('detected:',name,'->',expected)
    print(f'{len(mutations)}/{len(mutations)} actual reference mutations detected')


if __name__=='__main__':
    main()
