import assert from 'node:assert/strict';
import {test} from 'node:test';
import {mkdirSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
// Independent, finite fixture modules. No native artifact input or Atto compiler.
const header=[0,97,115,109,1,0,0,0];
const section=(id,p)=>[id,p.length,...p];
const name=s=>[s.length,...Buffer.from(s)];
function module(body){
  return Uint8Array.from([...header,...section(1,[1,0x60,0,1,0x7e]),
    ...section(3,[1,0]),...section(6,[1,0x7f,1,0x41,0,0x0b]),
    ...section(7,[2,...name('main'),0,0,...name('panic_code'),3,0]),
    ...section(10,[1,body.length+2,0,...body,0x0b])]);
}
const fixtures={
  normal:module([0x42,42]),
  overflow:module([0x41,1,0x24,0,0x00]),
  uncoded:module([0x00]),
  wrong_code:module([0x41,2,0x24,0,0x00]),
  stale_code:module([0x41,1,0x24,0,0x42,42]),
};
const expected={normal:'result:42',overflow:'trap:1',uncoded:'invalid',wrong_code:'invalid',stale_code:'invalid'};
function observe(bytes){
  const e=new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
  assert.equal(e.panic_code.value,0);
  try {
    const result=e.main();
    return typeof result==='bigint'&&e.panic_code.value===0?'result:'+result:'invalid';
  } catch(err) {
    if(!(err instanceof WebAssembly.RuntimeError))throw err;
    // V8 exposes RuntimeError rather than the typed Wasmtime trap enum.
    // The fixture contains only the explicit unreachable trap instruction.
    return e.panic_code.value===1?'trap:1':'invalid';
  }
}
if(process.argv[2]==='--emit'){
  const dir=process.argv[3];assert(dir);mkdirSync(dir,{recursive:true});
  for(const [n,b] of Object.entries(fixtures)){assert(WebAssembly.validate(b),n);writeFileSync(join(dir,n+'.wasm'),b);}
}else{
  for(const [n,b] of Object.entries(fixtures))test('outcome '+n,()=>{
    assert(WebAssembly.validate(b));assert.equal(observe(b),expected[n]);
  });
  test('fresh instances do not inherit a previous panic',()=>{
    const mod=new WebAssembly.Module(fixtures.overflow);
    const a=new WebAssembly.Instance(mod).exports,b=new WebAssembly.Instance(mod).exports;
    assert.throws(()=>a.main(),WebAssembly.RuntimeError);assert.equal(a.panic_code.value,1);
    assert.equal(b.panic_code.value,0);
  });
}
