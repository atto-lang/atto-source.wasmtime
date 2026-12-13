import assert from 'node:assert/strict';
import {test} from 'node:test';
import {writeFileSync,mkdirSync} from 'node:fs';
import {join} from 'node:path';
const header=[0,97,115,109,1,0,0,0];
const section=(id,p)=>{assert(p.length<128);return [id,p.length,...p];};
const name=s=>[s.length,...Buffer.from(s)];
const exp=(s,k,i)=>[...name(s),k,i];
const main=exp('main',0,0), panic=exp('panic_code',3,0);
const type=section(1,[1,0x60,0,1,0x7e]);
const func=section(3,[1,0]);
const glob=section(6,[1,0x7f,1,0x41,0,0x0b]);
const body=[0,0x42,42,0x0b];
function module({types=type,functions=func,storage=[],globals=glob,exports=[main,panic],code=body,after=[]}={}) {
  return Uint8Array.from([...header,...types,...functions,...storage,...globals,...section(7,[exports.length,...exports.flat()]),...after,...section(10,[1,code.length,...code])]);
}
const fixtures={
  scalar:module(),
  overflow:module({code:[0,0x41,1,0x24,0,0,0x0b]}),
  memory:module({storage:section(5,[1,1,1,2])}),
  table:module({storage:section(4,[1,0x70,0,1])}),
  missing_panic:module({exports:[main]}),
  extra_export:module({exports:[main,panic,exp('other',0,0)]}),
  immutable_panic:module({globals:section(6,[1,0x7f,0,0x41,0,0x0b])}),
  nonzero_panic:module({globals:section(6,[1,0x7f,1,0x41,1,0x0b])}),
  wrong_panic_type:module({globals:section(6,[1,0x7e,1,0x42,0,0x0b])}),
  extra_global:module({globals:section(6,[2,0x7f,1,0x41,0,0x0b,0x7f,0,0x41,0,0x0b])}),
  wrong_main_type:module({types:section(1,[1,0x60,0,1,0x7f]),code:[0,0x41,42,0x0b]}),
};
// This is fixture construction and reference execution, not the native
// admission validator. The native builder must independently deny negatives.
export const rejected=Object.keys(fixtures).filter(n=>!['scalar','overflow'].includes(n));
if(process.argv[2]==='--emit'){
  const dir=process.argv[3];assert(dir);mkdirSync(dir,{recursive:true});
  for(const [n,b] of Object.entries(fixtures)){assert(WebAssembly.validate(b),n);writeFileSync(join(dir,n+'.wasm'),b);}
} else {
  test('all intended positive and policy-negative modules are valid core Wasm',()=>{
    for(const [n,b] of Object.entries(fixtures))assert(WebAssembly.validate(b),n);
  });
  test('reference scalar and overflow ABI',()=>{
    for(const name of ['scalar','overflow']){
      const {exports:e}=new WebAssembly.Instance(new WebAssembly.Module(fixtures[name]));
      assert.deepEqual(Object.keys(e).sort(),['main','panic_code']);assert.equal(e.panic_code.value,0);
      if(name==='scalar'){assert.equal(e.main(),42n);assert.equal(e.panic_code.value,0);}
      else {assert.throws(()=>e.main(),WebAssembly.RuntimeError);assert.equal(e.panic_code.value,1);}
    }
  });
}
