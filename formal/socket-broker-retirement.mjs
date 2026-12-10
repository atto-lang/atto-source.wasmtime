// Serialized tenant shutdown / physical socket ownership reference.
// Abstract model only: does not execute Rust, Wasmtime, OS sockets, or real threads.
import assert from "node:assert/strict";

const actions = ["enqueue","register","start","cancel","complete","join","finishQueue","shutdown","destroy","drop"];
const key = s => s.join("");

function step(s, action, mutant = "correct") {
  const [alive, accepting, queueDebt, receiptDebt, worker] = s;
  const next = [...s];
  if (!alive) return {ok:false,next};
  const debt = () => queueDebt || receiptDebt || worker !== 0;
  switch (action) {
    case "enqueue":
      if (accepting && !queueDebt) { next[2]=1; return {ok:true,next}; }
      break;
    case "register":
      if ((accepting || mutant==="admitAfterShutdown") && !receiptDebt) {
        next[3]=1; return {ok:true,next};
      }
      break;
    case "start":
      if (accepting && worker===0 && !receiptDebt) {
        next[3]=1; next[4]=1; return {ok:true,next};
      }
      break;
    case "cancel":
      if (worker===1) {
        next[4]=2;
        if (mutant==="cancelDropsReceipt") next[3]=0;
        return {ok:true,next};
      }
      break;
    case "complete":
      if (worker===1 || worker===2) {
        next[4]=3;
        if (mutant==="completionIsAck") next[3]=0;
        return {ok:true,next};
      }
      break;
    case "join":
      if (worker===3) { next[4]=0; next[3]=0; return {ok:true,next}; }
      break;
    case "finishQueue":
      if (queueDebt) { next[2]=0; return {ok:true,next}; }
      break;
    case "shutdown":
      if (accepting) { next[1]=0; return {ok:true,next}; }
      break;
    case "destroy":
      if (!accepting && !queueDebt && !receiptDebt && worker===0 ||
          (mutant==="destroyIgnoresQueue" && !accepting && !receiptDebt && worker===0)) {
        next[0]=0; return {ok:true,next};
      }
      break;
    case "drop":
      if (!debt() || (mutant==="dropIgnoresWorker" && !queueDebt && !receiptDebt)) {
        next[0]=0; next[1]=0; return {ok:true,next};
      }
      break;
  }
  return {ok:false,next};
}

const initial=[1,1,0,0,0];
const seen=new Map([[key(initial),initial]]);
const pending=[initial];
let transitions=0,accepted=0,denied=0;
for (let i=0;i<pending.length;i++) {
  const state=pending[i];
  for (const action of actions) {
    const result=step(state,action);
    transitions++;
    if (result.ok) accepted++; else denied++;
    if (!result.ok) assert.equal(key(result.next),key(state),"denial must be atomic");
    if (result.next[0]===0)
      assert.ok(!result.next[1]&&!result.next[2]&&!result.next[3]&&!result.next[4],"release with outstanding ownership");
    if (!seen.has(key(result.next))) { seen.set(key(result.next),result.next); pending.push(result.next); }
  }
}
assert.equal(seen.size,21);
assert.equal(transitions,210);
assert.equal(accepted,48);
assert.equal(denied,162);

const mutants=["cancelDropsReceipt","completionIsAck","destroyIgnoresQueue","admitAfterShutdown"];
const found={};
for (const mutant of mutants) {
  let differences=0;
  let witness=null;
  for (const state of seen.values()) for (const action of actions) {
    const correct=step(state,action);
    const wrong=step(state,action,mutant);
    if (correct.ok!==wrong.ok || key(correct.next)!==key(wrong.next)) {
      differences++;
      witness ??= {state,action};
    }
  }
  assert.ok(differences>0,mutant+" survived");
  found[mutant]=differences;
}
// Fault-injected orphaned worker: even a missing receipt cannot make Drop safe.
const orphan=[1,0,0,0,1];
assert.equal(step(orphan,"drop").ok,false);
assert.equal(step(orphan,"drop","dropIgnoresWorker").ok,true);
found.dropIgnoresWorker="detected on fault-injected orphan worker";
assert.deepEqual(found,{cancelDropsReceipt:4,completionIsAck:8,destroyIgnoresQueue:1,admitAfterShutdown:2,dropIgnoresWorker:"detected on fault-injected orphan worker"});
console.log("SOCKET_BROKER_RETIREMENT_MODEL_PASS states=21 transitions=210 accepted=48 denied=162 mutants=5");
