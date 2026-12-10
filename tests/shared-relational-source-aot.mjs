// Test-only trusted build of pinned public .atto sources. Production policy untouched.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync,readFileSync,writeFileSync,existsSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,7,'compiler, builder, default debug runner, dev runner, release runner');
const [compiler,builder,denied,runner,release]=process.argv.slice(2).map(p=>resolve(p));
const pins={
  "stdlib/core/query_bounds.atto": "63d1c659e49967777fc6ff0240699d4c6fabf578",
  "conformance/relational/query_bounds.atto": "2b65b253e6ab249231bde83584d955d17818a961",
  "stdlib/core/query_truth.atto": "f9259c61f9197140144c6b56bd97613ff06ae1af",
  "conformance/relational/query_truth.atto": "5c740cb9201571ee90139c2a7967cb8ff58208f0",
  "stdlib/core/query_range.atto": "fc7ba6d56993570295563d22d3ba428ed8447146",
  "conformance/relational/query_range.atto": "ce2d82cb1bf6a278bcf83b364215f7705983bb43",
  "stdlib/core/query_key.atto": "9598b3416812fba835632dc1bc9f01e4437d48c1",
  "conformance/relational/query_key.atto": "d46d09c9c6a0a74b3e83282f3c385edf9b11973c"
};
const cases=[['query_bounds','query'],['query_truth','truth'],['query_range','ranges'],['query_key','keys']];
const digest=b=>createHash('sha256').update(b).digest('hex');
function load(p){
 const b=readFileSync(new URL('./fixtures/shared-relational-v1/'+p,import.meta.url));
 assert.equal(createHash('sha1').update(Buffer.from('blob '+b.length+'\0','ascii')).update(b).digest('hex'),pins[p],p);
 return new TextDecoder('utf-8',{fatal:true}).decode(b);
}
const dir=mkdtempSync(join(tmpdir(),'atto-relational-aot-'));
function invoke(bin,args){
 const r=spawnSync(bin,args,{cwd:dir,encoding:'utf8',timeout:60000,maxBuffer:1024*1024});
 assert.ifError(r.error);assert.equal(r.signal,null);return r;
}
function pass(bin,args){
 const r=invoke(bin,args);assert.equal(r.status,0,r.stderr);return r.stdout;
}
function reject(bin,args,reason){
 const r=invoke(bin,args);assert.ok(r.status>0);assert.equal(r.stdout,'');assert.match(r.stderr,reason);
}
try{
 for(const [name,alias] of cases){
  const p='stdlib/core/'+name+'.atto',core=load(p),entry=load('conformance/relational/'+name+'.atto');
  const header='import module '+alias+' from "'+p+'";\n';
  assert.ok(entry.startsWith(header));const body=entry.slice(header.length);
  assert.ok(body.includes(alias+'.')&&!body.includes('import'));
  const src=join(dir,name+'.atto'),wasm=join(dir,name+'.wasm'),aot=join(dir,name+'.cwasm');
  // Explicit fixture-only module flattening, not canonical linkage.
  writeFileSync(src,core+'\n'+body.replaceAll(alias+'.',''),{flag:'wx'});
  pass(compiler,[src,'-o',wasm]);
  const bytes=readFileSync(wasm),pin=digest(bytes);
  assert.ok(WebAssembly.validate(bytes),'invalid compiler output');
  // Structural inspection only; no guest execution in Node and no Wasm rewrite.
  // Native precompiler applies its own strict admission on exact emitted bytes.
  reject(builder,[wasm,'0'.repeat(64),aot],/sha.?256|digest|pin|hash/i);
  assert.ok(!existsSync(aot),'incorrect source pin published artifact');
  const metadata=pass(builder,[wasm,pin,aot]);
  const match=metadata.match(/^aot_sha256=([a-f0-9]{64})$/m);assert.ok(match);
  assert.equal(digest(readFileSync(aot)),match[1]);
  reject(denied,[aot,match[1]],/AOT execution is disabled unless/);
  reject(release,[aot,match[1]],/AOT execution is disabled unless/);
  assert.equal(pass(runner,[aot,match[1]]).trim(),'0',name);
  reject(runner,[aot,'0'.repeat(64)],/sha.?256|digest|pin|hash/i);
  console.log('RELATIONAL_WASMTIME_DEV_AOT_PASS '+name+' wasm='+pin+' native='+match[1]);
 }
 for(const [i,call] of ['query_row_valid(true,0)','query_row_valid(0)'].entries()){
  const src=join(dir,'bad'+i+'.atto'),out=join(dir,'bad'+i+'.wasm');
  writeFileSync(src,load('stdlib/core/query_bounds.atto')+'\npub fnc main() -> int { if '+call+' then return 1; fi return 0; }');
  const r=invoke(compiler,[src,'-o',out]);assert.equal(r.status,1);assert.ok(r.stderr.trim());assert.ok(!existsSync(out));
 }
 console.log('RELATIONAL_WASMTIME_DEV_AOT_PASS positive=4 typed_negative=2 security_controls=16');
}finally{rmSync(dir,{recursive:true,force:true});}
