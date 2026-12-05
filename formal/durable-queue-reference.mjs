// Finite independent reference model; not Rust or concurrent refinement.
function explore(mutation="none"){
  // Independent finite reference: two FIFO lanes, two actors, three
  // reusable operation IDs, four non-reusable sequence numbers.
  const limit=4, maxBytes=4, gen=1;
  const init={open:true,next:1,lanes:[[],[]]};
  const clone=s=>JSON.parse(JSON.stringify(s));
  const key=s=>JSON.stringify(s);
  const entries=s=>s.lanes.flat();
  const same=(a,b)=>a.seq===b.seq&&a.op===b.op&&a.actor===b.actor&&a.bytes===b.bytes;
  const invariant=s=>{
    const e=entries(s), c=e.filter(x=>x.claimed);
    return e.length<=3&&e.reduce((n,x)=>n+x.bytes,0)<=maxBytes
      &&new Set(e.map(x=>x.op)).size===e.length
      &&new Set(e.map(x=>x.seq)).size===e.length
      &&new Set(c.map(x=>x.actor)).size===c.length
      &&s.next>=1&&s.next<=limit+1
      &&s.lanes.every(l=>l.length<=2&&l.every((x,i)=>x.seq<s.next&&(!i||(!x.claimed&&l[i-1].seq<x.seq))));
  };
  function step(s,a){
    const t=clone(s), l=t.lanes[a.lane??0], e=entries(t);
    if(a.kind==="close"){t.open=false;return t;}
    if(a.kind==="enqueue"){
      if(!t.open||t.next>limit||l.length>=2||e.length>=3||e.reduce((n,x)=>n+x.bytes,0)+a.bytes>maxBytes
        ||(mutation!=="duplicate-op"&&e.some(x=>x.op===a.op)))return s;
      l.push({seq:t.next++,op:a.op,actor:a.actor,bytes:a.bytes,claimed:false});return t;
    }
    if(a.gen!==gen)return s;
    const i=l.findIndex(x=>same(x,a.ticket));if(i<0)return s;
    const x=l[i];
    if(a.kind==="claim"){
      if(!t.open||x.claimed||(mutation!=="claim-waiter"&&i!==0)
        ||(mutation!=="actor-reentry"&&e.some(y=>y.claimed&&y.actor===x.actor)))return s;
      x.claimed=true;return t;
    }
    if(a.kind==="finish"){
      if(i!==0||!x.claimed)return s;
    }else if(a.kind==="cancel"){
      if(x.claimed&&mutation!=="cancel-running")return s;
    }else throw Error("unknown action");
    l.splice(i,1);return t;
  }
  const actions=[{kind:"close"}];
  for(let lane=0;lane<2;lane++)for(let actor=1;actor<=2;actor++)for(let op=1;op<=3;op++)for(let bytes=1;bytes<=2;bytes++)
    actions.push({kind:"enqueue",lane,actor,op,bytes});
  const seen=new Set([key(init)]), queue=[init];let transitions=0,denials=0,drained=0;
  for(let q=0;q<queue.length;q++){
    const s=queue[q];if(!invariant(s))return {mutation,counterexample:"state invariant",state:s};
    if(!s.open&&entries(s).length===0)drained++;
    const local=[...actions];
    for(let lane=0;lane<2;lane++)for(const ticket of s.lanes[lane]){
      for(const kind of ["claim","finish","cancel"]){
        local.push({kind,lane,ticket,gen});
        local.push({kind,lane,ticket,gen:2});
        local.push({kind,lane,ticket:{...ticket,seq:0},gen});
      }
    }
    for(const a of local){
      const t=step(s,a);transitions++;
      const changed=key(t)!==key(s);
      if(!changed)denials++;
      if(!invariant(t))return {mutation,counterexample:"state invariant",action:a,state:s,after:t};
      if(changed&&a.kind==="cancel"&&a.ticket.claimed)return {mutation,counterexample:"running cancellation",action:a,state:s};
      if(changed&&a.gen!==undefined&&(a.gen!==gen||a.ticket.seq===0))return {mutation,counterexample:"foreign or stale ticket",action:a,state:s};
      if(!s.open&&(t.open||a.kind==="enqueue"&&changed||a.kind==="claim"&&changed))return {mutation,counterexample:"reopened",action:a,state:s};
      const k=key(t);if(!seen.has(k)){seen.add(k);queue.push(t);}
    }
  }
  return {mutation,states:seen.size,transitions,denials,drained};
}
const baseline=explore();
const mutations=["duplicate-op","claim-waiter","actor-reentry","cancel-running"].map(explore);
if(baseline.counterexample||baseline.states<1000||mutations.some(m=>!m.counterexample))throw Error(JSON.stringify({baseline,mutations}));
console.log(JSON.stringify({baseline,mutations}));
