function multiWorkerRecovery() {
  // Bounded serializable transition system: two keys, two worker slots,
  // two generations per slot. Atomic local commit/outbox and atomic
  // receiver effect/dedup assumed. No native runtime or storage refinement.
  const init={w:[[1,1],[1,1]],k:[[-1,0,0,0,0,0],[-1,0,0,0,0,0]]};
  // worker = [live,generation]; key = [owner,epoch,commits,effects,ack,outbox].
  const id=JSON.stringify, events=[];
  for(let w=0;w<2;w++){
    events.push({op:"crash",w},{op:"restart",w});
    for(let k=0;k<2;k++){
      events.push({op:"claim",w,k});
      for(let g=1;g<=2;g++)events.push({op:"commit",w,k,g});
    }
  }
  for(let k=0;k<2;k++)events.push({op:"deliver",k},{op:"ack",k});
  function step(s,e,m=""){
    const n={w:s.w.map(x=>x.slice()),k:s.k.map(x=>x.slice())};
    if(e.op==="crash"){
      if(!s.w[e.w][0])return s;
      n.w[e.w][0]=0;
      for(const x of n.k)if(x[0]===e.w||m==="crash_clears_peer"){x[0]=-1;x[1]=0;}
    }else if(e.op==="restart"){
      if(s.w[e.w][0]||s.w[e.w][1]===2)return s;
      n.w[e.w]=[1,s.w[e.w][1]+1];
    }else{
      const [owner,g,c,d,a,o]=s.k[e.k],x=n.k[e.k];
      if(e.op==="claim"&&s.w[e.w][0]&&!c&&(owner===-1||m==="steal_claim")){
        x[0]=e.w;x[1]=s.w[e.w][1];
      }else if(e.op==="commit"&&s.w[e.w][0]&&
        ((owner===e.w||m==="wrong_worker")&&owner!==-1&&
        (e.g===g&&e.g===s.w[e.w][1]||m==="stale_epoch")&&!c||
        (m==="duplicate_commit"&&c&&e.g===s.w[e.w][1]))){
        x[0]=-1;x[1]=0;x[2]++;x[5]=1;
      }else if(e.op==="deliver"&&o&&(!d||m==="duplicate_effect"))x[3]++;
      else if(e.op==="ack"&&o&&(d||m==="early_ack")){x[4]=1;x[5]=0;}
    }
    return id(n)===id(s)?s:n;
  }
  const rank=s=>s.k.reduce((r,[w,g,c,d,a])=>r+(a?0:d?1:c?2:w!==-1?3:4),0);
  function inv(s){
    for(const [w,g,c,d,a,o] of s.k){
      if(c>1)return "duplicate commit";
      if(d>1)return "duplicate effect";
      if(d>c||a>d)return "effect/ack ordering";
      if(o!==Number(c===1&&!a))return "outbox conservation";
      if(w===-1?g!==0:(!s.w[w][0]||s.w[w][1]!==g||c!==0))return "claim authority";
    }
    return "";
  }
  function walk(m=""){
    const q=[init],prev=[null],seen=new Map([[id(init),0]]);
    let attempts=0,changed=0,peerChecks=0,denied=0,progress=0,drains=0,maxDrain=0;
    const witness={wrongWorker:0,oldEpoch:0,crashWithPeer:0,peerAdvancedGeneration:0,bothClaimed:0};
    function failure(reason,i,e){
      const trace=e?[e]:[];
      while(prev[i]){trace.push(prev[i].e);i=prev[i].i;}
      return{reason,trace:trace.reverse()};
    }
    for(let i=0;i<q.length;i++){
      const s=q[i],r=rank(s);
      if(inv(s))return failure(inv(s),i);
      if(s.k.every(x=>x[0]!==-1)&&s.k[0][0]!==s.k[1][0])witness.bothClaimed++;
      if(s.k.some(x=>x[0]!==-1&&s.w[1-x[0]][1]>1))witness.peerAdvancedGeneration++;
      if(!m&&s.w.some(x=>x[0])){
        // Constructive drain schedule after the last crash. At least one
        // worker stays live; all enabled selected actions eventually execute.
        let t=s,steps=0;
        while(rank(t)>0){
          const k=t.k.findIndex(x=>!x[4]),[owner,g,c,d]=t.k[k];
          const e=c?(d?{op:"ack",k}:{op:"deliver",k}):owner!==-1?
            {op:"commit",k,w:owner,g}:{op:"claim",k,w:t.w.findIndex(x=>x[0])};
          const n=step(t,e);
          if(rank(n)!==rank(t)-1)return failure("constructive progress",i,e);
          t=n;steps++;
          if(steps>8)return failure("drain bound",i,e);
        }
        if(steps!==r)return failure("rank length",i);
        drains++;maxDrain=Math.max(maxDrain,steps);
      }
      for(const e of events){
        attempts++;
        const n=step(s,e,m),diff=n!==s;
        if(e.op==="claim"&&s.k[e.k][0]!==-1&&diff)return failure("claim overwrite",i,e);
        if(e.op==="commit"){
          const [owner,g,c]=s.k[e.k];
          const allowed=s.w[e.w][0]===1&&owner===e.w&&e.g===g&&e.g===s.w[e.w][1]&&!c;
          if(!allowed){denied++;if(owner!==-1&&owner!==e.w&&s.w[e.w][0]&&e.g===s.w[e.w][1])witness.wrongWorker++;
            if(owner===e.w&&e.g<g)witness.oldEpoch++;}
          if(!allowed&&diff)return failure(c?"duplicate commit":"commit authority",i,e);
          if(allowed&&!diff)return failure("lost valid commit",i,e);
        }
        if(e.k!==undefined){
          peerChecks++;
          if(id(s.k[1-e.k])!==id(n.k[1-e.k]))return failure("peer message changed",i,e);
          if(id(s.w)!==id(n.w))return failure("message changes worker",i,e);
        }
        if(e.op==="crash"&&s.w[e.w][0]){
          for(let k=0;k<2;k++)if(s.k[k][0]===1-e.w){
            witness.crashWithPeer++;
            if(id(s.k[k])!==id(n.k[k]))return failure("peer claim lost on crash",i,e);
          }
        }
        for(let k=0;k<2;k++)for(const j of [2,3,4])
          if(n.k[k][j]<s.k[k][j])return failure("durable regression",i,e);
        if(inv(n))return failure(inv(n),i,e);
        if(diff){changed++;if(e.k!==undefined){progress++;if(rank(n)!==r-1)return failure("rank does not decrease",i,e);}}
        const k=id(n);if(!seen.has(k)){seen.set(k,q.length);q.push(n);prev.push({i,e});}
      }
    }
    return {states:q.length,attempts,changed,peerChecks,denied,progress,drains,maxDrain,witness};
  }
  const baseline=walk();
  if(baseline.reason||!Object.values(baseline.witness).every(x=>x>0))throw Error("baseline "+id(baseline));
  const counts=[baseline.states,baseline.attempts,baseline.changed,baseline.peerChecks,baseline.denied,baseline.progress,baseline.drains,baseline.maxDrain];
  if(id(counts)!==id([408,8160,1324,6528,3088,672,344,8]))throw Error("coverage drift "+id(counts));
  let handoff=init;
  for(const e of [{op:"claim",w:0,k:0},{op:"crash",w:0},{op:"claim",w:1,k:0},{op:"restart",w:0}])handoff=step(handoff,e);
  if(handoff.k[0][0]!==1||step(handoff,{op:"commit",w:0,k:0,g:1})!==handoff||step(handoff,{op:"commit",w:0,k:0,g:2})!==handoff)throw Error("handoff fence");
  const committed=step(handoff,{op:"commit",w:1,k:0,g:1});
  if(committed.k[0][2]!==1)throw Error("handoff commit");
  const wanted={steal_claim:"claim overwrite",wrong_worker:"commit authority",stale_epoch:"commit authority",duplicate_commit:"duplicate commit",duplicate_effect:"duplicate effect",early_ack:"effect/ack ordering",crash_clears_peer:"peer claim lost on crash"};
  const mutants={};for(const [m,expected] of Object.entries(wanted)){const r=walk(m);if(r.reason!==expected)throw Error(m+" "+id(r));mutants[m]=r;}
  return {baseline,mutants,handoffWitness:true};
}
console.log(JSON.stringify(multiWorkerRecovery()));
