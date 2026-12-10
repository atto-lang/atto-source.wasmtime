// Test-only local precompilation of the pinned public scalar fixture; no production admission.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync,readFileSync,writeFileSync,existsSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,7,'compiler, builder, default debug runner, dev runner, release runner');
const [compiler,builder,denied,runner,release]=process.argv.slice(2).map(p=>resolve(p));
const bytes=readFileSync(new URL('../contracts/queue-delivery-v1/lease-guards.atto',import.meta.url));
const sha1=createHash('sha1').update(Buffer.from('blob '+bytes.length+'\0','ascii')).update(bytes).digest('hex');
assert.equal(sha1,'3618b3090f30a25c727d47538b811ed82bd87175');
const source=new TextDecoder('utf-8',{fatal:true}).decode(bytes);
const pairs=[
 ['if now < watermark { return 0; }','if now < 0 - 1 { return 0; }'],
 ['if deadline > now { return 0; }','if deadline > now + 1 { return 0; }'],
 ['if now < deadline {','if now < deadline + 1 {'],
 ['if token eq epoch {','if token > 0 {'],
 ['if deadline < proposed { return 1; }','if deadline < proposed + 1 { return 1; }']
];
const cases=[['base',source,'42']];
for(const [i,[needle,replacement]] of pairs.entries()){
 assert.equal(source.split(needle).length,2);
 cases.push(['mutant-'+i,source.replace(needle,replacement),'1']);
}
const digest=b=>createHash('sha256').update(b).digest('hex');
const dir=mkdtempSync(join(tmpdir(),'atto-queue-aot-'));
function invoke(bin,args){
 const r=spawnSync(bin,args,{cwd:dir,encoding:'utf8',timeout:60000,maxBuffer:1024*1024});
 assert.ifError(r.error);assert.equal(r.signal,null);return r;
}
function pass(bin,args){const r=invoke(bin,args);assert.equal(r.status,0,r.stderr);return r.stdout;}
function reject(bin,args,reason){const r=invoke(bin,args);assert.ok(r.status>0);assert.equal(r.stdout,'');assert.match(r.stderr,reason);}
try{
 for(const [name,program,expected] of cases){
  const src=join(dir,name+'.atto'),wasm=join(dir,name+'.wasm'),aot=join(dir,name+'.cwasm');
  writeFileSync(src,program,{flag:'wx'});
  pass(compiler,[src,'-o',wasm]);
  const emitted=readFileSync(wasm),pin=digest(emitted);
  assert.ok(WebAssembly.validate(emitted),'invalid compiler output');
  // Inspect imports only. Guest execution must be native and the bytes unmodified.
  assert.deepEqual(WebAssembly.Module.imports(new WebAssembly.Module(emitted)),[]);
  reject(builder,[wasm,'0'.repeat(64),aot],/sha.?256|digest|pin|hash/i);
  assert.ok(!existsSync(aot),'incorrect source pin published artifact');
  const metadata=pass(builder,[wasm,pin,aot]);
  const match=metadata.match(/^aot_sha256=([a-f0-9]{64})$/m);assert.ok(match);
  assert.equal(digest(readFileSync(aot)),match[1]);
  reject(denied,[aot,match[1]],/AOT execution is disabled unless/);
  reject(release,[aot,match[1]],/AOT execution is disabled unless/);
  assert.equal(pass(runner,[aot,match[1]]).trim(),expected,name);
  reject(runner,[aot,'0'.repeat(64)],/sha.?256|digest|pin|hash/i);
  console.log('QUEUE_LEASE_WASMTIME_DEV_AOT '+name+' expected='+expected+' wasm='+pin+' native='+match[1]);
 }
 console.log('QUEUE_LEASE_WASMTIME_DEV_AOT_PASS cases=27 mutants=5 security_controls=24');
}finally{rmSync(dir,{recursive:true,force:true});}
