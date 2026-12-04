import assert from 'node:assert/strict';
import {digest,publishReceipt} from './source-parity-receipt.mjs';
import {existsSync, readFileSync, statSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {spawnSync} from 'node:child_process';

// The fixed expectations are independent of the producer and both runtimes.
const cases = [['scalar_direct','42'],['scalar_wrappers','69'],['scalar_signed','-42'],['scalar_overflow','trap:1']];
function observeWasm(bytes) {
  assert(WebAssembly.validate(bytes));
  const mod = new WebAssembly.Module(bytes);
  assert.deepEqual(WebAssembly.Module.imports(mod), []);
  const e = new WebAssembly.Instance(mod).exports;
  assert.deepEqual(Object.keys(e).sort(), ['main','panic_code']);
  assert(e.panic_code instanceof WebAssembly.Global);
  return observe(e);
}
function observe(e, js = false) {
  assert.equal(typeof e.main, 'function');
  assert.equal(e.panic_code.value, 0);
  let result;
  try { result = e.main(); }
  catch (error) {
    const correct = js ? error instanceof Error && error.message === 'E_PANIC:1' : error instanceof WebAssembly.RuntimeError;
    if (correct && e.panic_code.value === 1) return 'trap:1';
    throw error;
  }
  assert.equal(typeof result,'bigint');
  assert.equal(e.panic_code.value,0);
  return String(result);
}
async function observeEsm(bytes) {
  const m = await import('data:text/javascript;base64,'+bytes.toString('base64'));
  assert.deepEqual(Object.keys(m).sort(),['actorNames','instantiate']);
  assert.deepEqual(m.actorNames,[]);
  const {exports:e}=m.instantiate(Object.freeze({}));
  assert.deepEqual(Object.keys(e).sort(),['main','panic_code']);
  return observe(e,true);
}
function compile(compiler,source,out,js,accept) {
  assert(!existsSync(out),'output must be absent before compiling');
  const r=spawnSync(compiler,[...(js?['--emit=js']:[]),source,'-o',out],{encoding:'utf8',timeout:120_000,maxBuffer:1024*1024});
  assert.ifError(r.error);
  assert.equal(r.signal,null);
  if (!accept) {assert.equal(r.status,1,'expected language diagnostic');assert(!existsSync(out),'rejected program published artifact');return;}
  assert.equal(r.status,0,r.stderr);
  assert(statSync(out).isFile());
  const bytes=readFileSync(out);assert(bytes.length>0&&bytes.length<=1024*1024);
  return bytes;
}
async function selfTest() {
  const wasm = Buffer.from([0,97,115,109,1,0,0,0,1,5,1,96,0,1,126,3,2,1,0,6,6,1,127,1,65,0,11,7,21,2,4,109,97,105,110,0,0,10,112,97,110,105,99,95,99,111,100,101,3,0,10,6,1,4,0,66,42,11]);
  const esm = body=>Buffer.from(`export const actorNames=[];export function instantiate(){const panic_code={value:0};return {exports:{main(){${body}},panic_code}}}`);
  assert.equal(observeWasm(wasm),'42');
  assert.equal(await observeEsm(esm('return 42n')),'42');
  assert.equal(await observeEsm(esm("panic_code.value=1;throw Error('E_PANIC:1')")),'trap:1');
  assert.throws(()=>observeWasm(wasm.subarray(0,-1)));
  await assert.rejects(observeEsm(esm('return 42')));
  await assert.rejects(observeEsm(esm('panic_code.value=1;return 42n')));
  await assert.rejects(observeEsm(esm("throw Error('E_PANIC:1')")));
  console.log('SOURCE_PARITY_GATE_SELF_TEST positive=3 negative=4');
}
if(process.argv[2]==='--self-test') {await selfTest();}
else {
  const [compilerPath,outPath,producer]=process.argv.slice(2);
  assert(compilerPath&&outPath&&/^[0-9a-f]{40}$/.test(producer||''));
  const compiler=resolve(compilerPath),dir=resolve(outPath);
  const rows=[];
  for(const [name,expected] of cases){
    const source=join('tests','atto-source-fixtures',name+'.atto');
    const sourceHash=digest(readFileSync(source));
    const wasm=compile(compiler,source,join(dir,name+'.wasm'),false,true);
    const esm=compile(compiler,source,join(dir,name+'.mjs'),true,true);
    assert.equal(observeWasm(wasm),expected,`Wasm ${name}`);
    assert.equal(await observeEsm(esm),expected,`ESM ${name}`);
    assert.equal(digest(readFileSync(source)),sourceHash,'source changed during compilation');
    const row={case:name,source_sha256:sourceHash,wasm_sha256:digest(wasm),esm_sha256:digest(esm)};
    rows.push(row);
    console.log(JSON.stringify({producer,...row,expected}));
  }
  for(const js of [false,true])compile(compiler,'tests/atto-source-fixtures/scalar_reject.atto',join(dir,js?'reject.mjs':'reject.wasm'),js,false);
  publishReceipt(dir,producer,rows);
  console.log('ATTO_SOURCE_NODE_WASM_ESM=8 NEGATIVE_COMPILER_REJECTIONS=2');
}
