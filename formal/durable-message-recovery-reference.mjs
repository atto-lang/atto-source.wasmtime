function recoveryAudit() {
  // Finite reference: two distinct keys, one worker, generations 1..3.
  // Local commit and outbox creation are atomic; receiver deduplication is
  // durable and atomic with its effect. ACK and actor crashes are independent.
  // Not a storage, weak-memory, power-loss or production runtime proof.
  const initial = {g:1, up:true, keys:[[0,0,0,0,0],[0,0,0,0,0]]};
  // key = [claim epoch, committed effects, receiver effects, ack, outbox]
  const variants = {
    duplicate_commit:"local exactly-once",
    duplicate_delivery:"receiver exactly-once",
    ack_before_effect:"ack requires effect",
    stale_commit:"stale generation changed state",
    crash_keeps_claim:"offline claim",
    lost_outbox:"outbox conservation",
    send_before_commit:"receiver requires commit"
  };
  const encode = s => JSON.stringify(s);
  const events = [{op:"crash"},{op:"restart"}];
  for (let k=0;k<2;k++) {
    events.push({op:"claim",k},{op:"deliver",k},{op:"ack",k});
    for (let epoch=1;epoch<=3;epoch++) events.push({op:"commit",k,epoch});
  }
  function step(s,e,mut) {
    const n = {g:s.g,up:s.up,keys:s.keys.map(x=>x.slice())};
    if (e.op==="crash") {
      if (!s.up) return s;
      n.up=false;
      if (mut!=="crash_keeps_claim") n.keys.forEach(x=>x[0]=0);
      return n;
    }
    if (e.op==="restart") {
      if (s.up||s.g===3) return s;
      n.up=true;n.g++;return n;
    }
    const [q,c,a,d,o]=s.keys[e.k], x=n.keys[e.k];
    if (e.op==="claim"&&s.up&&!c&&!q) x[0]=s.g;
    else if (e.op==="commit"&&s.up&&q===s.g&&
      (e.epoch===s.g||mut==="stale_commit")&&(!c||mut==="duplicate_commit")) {
      x[1]++;if(mut!=="lost_outbox")x[4]=1;
    } else if (e.op==="deliver"&&((c&&o)||mut==="send_before_commit")&&
      (!a||mut==="duplicate_delivery")) x[2]++;
    else if (e.op==="ack"&&o&&(a||mut==="ack_before_effect")) {x[3]=1;x[4]=0;}
    return encode(s)===encode(n)?s:n;
  }
  function violation(s) {
    for (const [q,c,a,d,o] of s.keys) {
      if(c>1)return "local exactly-once";
      if(a>1)return "receiver exactly-once";
      if(a>c)return "receiver requires commit";
      if(d>a)return "ack requires effect";
      if(o!==Number(c===1&&d===0))return "outbox conservation";
      if(!s.up&&q!==0)return "offline claim";
      if(q!==0&&q!==s.g)return "claim generation";
    }
    return null;
  }
  function explore(mut) {
    const queue=[{s:initial,trace:[]}],seen=new Set([encode(initial)]);
    let edges=0,changes=0,deniedStale=0,recovery=0,peerChecks=0;
    const witnesses={crashBeforeCommit:false,crashAfterCommit:false,
      crashAfterDelivery:false,replayDelivery:false,staleCommit:false,bothAcked:false};
    for(let i=0;i<queue.length;i++) {
      const {s,trace}=queue[i];
      const v=violation(s);if(v)return {violation:v,trace};
      if(s.keys.every(x=>x[3]===1))witnesses.bothAcked=true;
      for(let k=0;k<2;k++) {
        const [q,c,a,d,o]=s.keys[k];
        if(c&&!d) {
          let t=step(s,{op:"deliver",k},mut);
          t=step(t,{op:"ack",k},mut);
          if(t.keys[k][3]!==1)return {violation:"conditional drain",trace};
          recovery++;
        }
        if(s.up&&q&&!c)witnesses.crashBeforeCommit=true;
        if(s.up&&c&&!a)witnesses.crashAfterCommit=true;
        if(s.up&&a&&!d)witnesses.crashAfterDelivery=true;
        if(a&&o&&step(s,{op:"deliver",k},mut)===s)witnesses.replayDelivery=true;
      }
      for(const e of events) {
        const n=step(s,e,mut);edges++;
        const path=[...trace,e];
        if(e.op==="commit"&&e.epoch!==s.g) {
          if(n!==s)return {violation:"stale generation changed state",trace:path};
          deniedStale++;
          if(e.epoch<s.g&&s.up&&s.keys[e.k][0]===s.g&&!s.keys[e.k][1])witnesses.staleCommit=true;
        }
        if(e.k!==undefined) {
          peerChecks++;
          if(encode(s.keys[1-e.k])!==encode(n.keys[1-e.k]))return {violation:"peer isolation",trace:path};
        }
        for(let k=0;k<2;k++)for(const j of [1,2,3])
          if(n.keys[k][j]<s.keys[k][j])return {violation:"durable regression",trace:path};
        const bad=violation(n);if(bad)return {violation:bad,trace:path};
        if(n!==s)changes++;
        const id=encode(n);
        if(!seen.has(id)){seen.add(id);queue.push({s:n,trace:path});}
      }
    }
    return {states:seen.size,edges,changes,deniedStale,recovery,peerChecks,witnesses};
  }
  const baseline=explore(null);
  if(baseline.violation||!Object.values(baseline.witnesses).every(Boolean))
    throw Error("baseline failed "+JSON.stringify(baseline));
  const expectedCounts=[201,2814,465,804,196,2412];
  const counts=[baseline.states,baseline.edges,baseline.changes,baseline.deniedStale,baseline.recovery,baseline.peerChecks];
  if(encode(counts)!==encode(expectedCounts))throw Error("coverage drift "+encode(counts));
  // Explicit stale request from an earlier incarnation, after reacquiring.
  let s=initial;
  for(const e of [{op:"claim",k:0},{op:"crash"},{op:"restart"},{op:"claim",k:0}])s=step(s,e,null);
  if(step(s,{op:"commit",k:0,epoch:1},null)!==s ||
     step(s,{op:"commit",k:0,epoch:1},"stale_commit")===s)
    throw Error("old-incarnation witness failed");
  const mutants={};
  for(const [name,expected] of Object.entries(variants)){
    const r=explore(name);
    if(r.violation!==expected)throw Error("wrong mutant outcome "+name+" "+JSON.stringify(r));
    mutants[name]=r;
  }
  return {baseline,mutants,oldIncarnationWitness:true};
}
console.log(JSON.stringify(recoveryAudit()));
