import assert from 'node:assert/strict';
function verify(){
 const lane=[0,0,1,1], actor=[0,1,0,1], weights=[1,2,4,8], init=[1,0,0,0,0];
 const key=s=>s.join(",");
 // 0 queued, 1 claimed, 2 retired. First word is admission.
 function step(s,a,mutant=""){
   const t=s.slice(); if(a===16){t[0]=0;return [1,t]}
   const i=a%4,op=Math.floor(a/4),status=s[i+1];
   const first=lane.findIndex((l,j)=>l===lane[i]&&s[j+1]!==2);
   const isHead=first===i;
   if(op===0){
     if((!s[0]&&mutant!=="reopen")||status!==0||(!isHead&&mutant!=="fifo"))return [-1,t];
     if(actor.some((x,j)=>x===actor[i]&&s[j+1]===1)&&mutant!=="reentrant")return [0,t];
     t[i+1]=1;return [1,t]
   }
   if(op===1&&(status!==1||!isHead))return [-1,t];
   if(op===2&&((status!==0&&!(mutant==="cancel-running"&&status===1))||!isHead))return [-1,t];
   if(op===3&&(status!==0||isHead))return [-1,t];
   t[i+1]=2;
   const next=lane.findIndex((l,j)=>l===lane[i]&&t[j+1]!==2);
   return [op===3||next<0?1:next+2,t]
 }
 function check(s,a,res,t){
   const active=t.slice(1).filter(v=>v!==2).length;
   const debt=t.slice(1).reduce((n,v,i)=>n+(v!==2?weights[i]:0),0);
   const before=s.slice(1).filter(v=>v!==2).length;
   if(!s[0]&&t[0])throw Error("reopened");
   if(res<=0&&key(s)!==key(t))throw Error("failed operation mutated");
   for(let i=0;i<4;i++){
      if(s[i+1]===2&&t[i+1]!==2)throw Error("resurrection");
      if(t[i+1]===1&&lane.some((l,j)=>l===lane[i]&&j<i&&t[j+1]!==2))throw Error("FIFO");
      if(t[i+1]===1&&actor.some((v,j)=>v===actor[i]&&j!==i&&t[j+1]===1))throw Error("nonreentrant");
      if(!s[0]&&s[i+1]===0&&t[i+1]===1)throw Error("claim while quiescing");
      if(s[i+1]===1&&t[i+1]===2&&!(a===i+4&&res>0))throw Error("claimed work canceled");
   }
   if(active>before||debt<0)throw Error("debt conservation");
 }
 const states=[init],seen=new Set([key(init)]);let edges=0,denied=0,blocked=0,accepted=0,drained=0;
 for(let n=0;n<states.length;n++){
   const s=states[n];if(!s[0]&&s.slice(1).every(v=>v===2))drained++;
   for(let a=0;a<17;a++){const [res,t]=step(s,a);check(s,a,res,t);edges++;if(res<0)denied++;else if(res===0)blocked++;else accepted++;if(!seen.has(key(t))){seen.add(key(t));states.push(t)}}
 }
 const witnesses={};for(const m of ["fifo","reentrant","reopen","cancel-running"]){let count=0;for(const s of states)for(let a=0;a<17;a++){const [r,t]=step(s,a,m);try{check(s,a,r,t)}catch{count++}}if(!count)throw Error("survived "+m);witnesses[m]=count}
 return {states:states.length,edges,denied,blocked,accepted,drained,witnesses};
}
const result=verify();
assert.deepEqual(result,{"states":88,"edges":1496,"denied":1170,"blocked":10,"accepted":316,"drained":1,"witnesses":{"fifo":20,"reentrant":10,"reopen":32,"cancel-running":64}});
console.log(JSON.stringify(result));
