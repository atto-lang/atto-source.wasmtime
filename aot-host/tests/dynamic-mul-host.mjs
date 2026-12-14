// Handwritten portable Wasm guests, not Atto-emitted code. AOT mode is for
// the existing isolated debug smoke lane only; never accepts external artifacts.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
const MIN=-(1n<<63n), MAX=(1n<<63n)-1n;
const edges=[MIN,MIN+1n,-3037000500n,-3037000499n,-2n,-1n,0n,1n,2n,3037000499n,3037000500n,MAX-1n,MAX];
const hash=b=>createHash('sha256').update(b).digest('hex');
function uleb(n){const bytes=[];do{let b=n&127;n>>>=7;if(n)b|=128;bytes.push(b);}while(n);return bytes;}
function sleb(n){const bytes=[];for(;;){let b=Number(n&127n);n>>=7n;const done=(n===0n&&!(b&64))||(n===-1n&&!!(b&64));bytes.push(done?b:b|128);if(done)return bytes;}}
const section=(id,data)=>[id,...uleb(data.length),...data];
const str=s=>[...uleb(s.length),...Buffer.from(s)];
const c=n=>[0x42,...sleb(n)], get=i=>[0x20,i], set=i=>[0x21,i];
function guest(a,b){
  // locals: a, b, unsigned magnitude of a, magnitude of b, signed limit.
  // Select unsigned magnitude using the original signed sign bit, not abs(i64).
  const mag=i=>[...c(0n),...get(i),0x7d,...get(i),...get(i),...c(0n),0x53,0x1b];
  const code=[1,5,0x7e,...c(a),...set(0),...c(b),...set(1),
    ...mag(0),...set(2),...mag(1),...set(3),
    ...c(MIN),...c(MAX),...get(0),...get(1),0x85,...c(0n),0x53,0x1b,...set(4),
    ...get(3),0x50,0x04,0x40,0x05,
      ...get(2),...get(4),...get(3),0x80,0x56,0x04,0x40,0x00,0x0b,
    0x0b,...get(0),...get(1),0x7e,0x0b];
  return Uint8Array.from([0,97,115,109,1,0,0,0,
    ...section(1,[1,0x60,0,1,0x7e]),...section(3,[1,0]),
    ...section(5,[1,1,2,2]),...section(7,[2,...str('main'),0,0,...str('memory'),2,0]),
    ...section(10,[1,...uleb(code.length),...code])]);
}
function verifyNode(bytes,expected){
  assert(WebAssembly.validate(bytes));const m=new WebAssembly.Module(bytes);
  assert.deepEqual(WebAssembly.Module.imports(m),[]);
  const {main,memory}=new WebAssembly.Instance(m).exports;
  assert.equal(memory.buffer.byteLength,131072);
  if(expected===null)assert.throws(()=>main(),e=>e instanceof WebAssembly.RuntimeError&&/unreachable/i.test(e.message));
  else assert.equal(main(),expected);
}
function run(cmd,args){const r=spawnSync(cmd,args,{encoding:'utf8',timeout:30000,maxBuffer:1048576});assert.ifError(r.error);assert.equal(r.signal,null);return r;}
function main(){
  const args=process.argv.slice(2);assert(args.length===0||(args.length===3&&args[0]==='--aot'),'use --aot BUILDER DEBUG_RUNNER only in isolated development');
  const aot=args.length===3;const builder=aot?resolve(args[1]):null, runner=aot?resolve(args[2]):null;
  const work=mkdtempSync(join(tmpdir(),'atto-mul-host-'));let values=0,overflows=0;
  try{
    for(const a of edges)for(const b of edges){
      const p=a*b,expected=p>=MIN&&p<=MAX?p:null,bytes=guest(a,b);
      verifyNode(bytes,expected);
      if(aot){
        const input=join(work,`${values+overflows}.wasm`),out=input+'.cwasm';
        writeFileSync(input,bytes,{flag:'wx'});const digest=hash(bytes);
        const build=run(builder,[input,digest,out]);assert.equal(build.status,0,build.stderr);assert.equal(build.stderr,'');
        const artifact=readFileSync(out),pin=hash(artifact);
        assert.equal(build.stdout,`wasm_sha256=${digest}\naot_sha256=${pin}\n`);
        const got=run(runner,[out,pin]);
        if(expected===null){assert.notEqual(got.status,0);assert.equal(got.stdout,'');assert.match(got.stderr,/unreachable/i);}
        else {assert.equal(got.status,0,got.stderr);assert.equal(got.stderr,'');assert.equal(got.stdout,`${expected}\n`);}
      }
      if(expected===null)overflows++;else values++;
    }
    assert.equal(values,99);assert.equal(overflows,70);
    console.log(`DYNAMIC_MUL_HOST_PASS cases=169 values=99 overflows=70 node=EXECUTED wasmtime=${aot?'EXECUTED':'NOT_EXECUTED'} compiler=HANDWRITTEN_WASM`);
  }finally{rmSync(work,{recursive:true,force:true});}
}
main();
