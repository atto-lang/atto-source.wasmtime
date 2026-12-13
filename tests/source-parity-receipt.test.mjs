import assert from 'node:assert/strict';
import {test} from 'node:test';
import {mkdtempSync,readFileSync,rmSync,existsSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {sourceCases,digest,encodeReceipt,publishReceipt} from './source-parity-receipt.mjs';
const producer='a'.repeat(40);
const rows=sourceCases.map((name,i)=>({case:name,source_sha256:digest('source'+i),wasm_sha256:digest('wasm'+i),esm_sha256:digest('esm'+i)}));
test('canonical ordered receipt',()=>{
  const expected=['atto-source-parity-v1 '+producer,...rows.map(r=>[r.case,r.source_sha256,r.wasm_sha256,r.esm_sha256].join(' '))].join('\n')+'\n';
  assert.equal(encodeReceipt(producer,rows),expected);
});
for(const [name,p,r] of [
  ['bad producer','A'.repeat(40),rows],['short producer','a'.repeat(39),rows],
  ['missing case',producer,rows.slice(1)],['extra case',producer,[...rows,rows[0]]],
  ['duplicate case',producer,[rows[0],rows[0],...rows.slice(2)]],
  ['reordered case',producer,[rows[1],rows[0],...rows.slice(2)]],
  ['bad source digest',producer,[{...rows[0],source_sha256:'x'.repeat(64)},...rows.slice(1)]],
  ['short Wasm digest',producer,[{...rows[0],wasm_sha256:'0'.repeat(63)},...rows.slice(1)]],
  ['bad ESM digest',producer,[{...rows[0],esm_sha256:'A'.repeat(64)},...rows.slice(1)]],
])test('reject '+name,()=>assert.throws(()=>encodeReceipt(p,r)));
test('exclusive publish and failure atomicity',()=>{
  const dir=mkdtempSync(join(tmpdir(),'atto-parity-'));
  try {
    const path=join(dir,'source-parity-v1.txt');
    assert.throws(()=>publishReceipt(dir,producer,rows.slice(1)));
    assert(!existsSync(path));
    publishReceipt(dir,producer,rows);
    const bytes=readFileSync(path);
    assert.throws(()=>publishReceipt(dir,producer,rows),{code:'EEXIST'});
    assert.deepEqual(readFileSync(path),bytes);
  } finally {rmSync(dir,{recursive:true,force:true});}
});
