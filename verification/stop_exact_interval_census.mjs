import assert from 'node:assert/strict';
const rank=([q,r,d,o,done,retired,w,p,u])=>2*q+r+d+o+w+p+u;
const low=s=>rank(s)-Math.min(s[0],s[7]);
const valid=([q,r,d,o,done,retired,w,p,u],a,Q,C)=>[q,r,d,o,done,retired,w,p,u].every(x=>x>=0)&&q<=Q&&w<=C&&r+p<=w&&q+r+d+o+done+retired===a&&u<=1&&(u===1||(q===0&&d===0));
function edges(s){const [q,r,d,o,done,retired,w,p,u]=s;return [q>0&&p>0?[q-1,r+1,d,o,done,retired,w,p-1,u]:null,q>0&&u===1?[q-1,r,d+1,o,done,retired,w,p,u]:null,q>0?[q-1,r,d,o+1,done,retired,w,p,u]:null,d>0?[q,r,d-1,o,done,retired+1,w,p,u]:null,o>0?[q,r,d,o-1,done,retired+1,w,p,u]:null,r>0?[q,r-1,d,o,done+1,retired,w,p,u]:null,p>0?[q,r,d,o,done,retired,w,p-1,u]:null,w>r+p?[q,r,d,o,done,retired,w-1,p,u]:null,u===1&&q===0&&d===0?[q,r,d,o,done,retired,w,p,0]:null]}
let states=0,transitions=0,returned=0,paths=0,profiles=0,maxrank=0;const kinds=Array(9).fill(0);
for(let a=0;a<=8;a++)for(let Q=1;Q<=4;Q++)for(let C=1;C<=4;C++){
 let profileMax=0;const memo=new Map();
 function allLengths(s){const key=s.join(',');if(memo.has(key))return memo.get(key);let result=0;const es=edges(s);if(rank(s)===0)result=1;else for(const t of es)if(t)result|=allLengths(t)<<1;memo.set(key,result);return result;}
 for(let q=0;q<=Math.min(a,Q);q++)for(let r=0;r<=a-q;r++)for(let d=0;d<=a-q-r;d++)for(let o=0;o<=a-q-r-d;o++)for(let done=0;done<=a-q-r-d-o;done++)for(let w=r;w<=C;w++)for(let p=0;p<=w-r;p++)for(let u=0;u<=1;u++){
 const s=[q,r,d,o,done,a-q-r-d-o-done,w,p,u];if(!valid(s,a,Q,C))continue;states++;const R=rank(s),L=low(s);profileMax=Math.max(profileMax,R);if(u===0&&q+r+d+o+w+p>0)returned++;
 const es=edges(s);assert.equal(es.some(Boolean),R>0);for(let i=0;i<9;i++){const t=es[i];if(!t)continue;transitions++;kinds[i]++;assert(valid(t,a,Q,C));assert.equal(R-rank(t),i===0?2:1);assert([0,1].includes(L-low(t)));}
 // Independent dynamic programming computes ALL lengths, not just constructive paths.
 let wanted=0;for(let k=L;k<=R;k++){wanted|=1<<k;paths++;}assert.equal(allLengths(s),wanted,`length interval ${s}`);
 }
 assert.equal(profileMax,a+Math.min(a,Q)+2*C+1);profiles++;maxrank=Math.max(maxrank,profileMax);
}
assert.deepEqual([states,transitions,returned,paths,profiles,maxrank],[255826,995310,35716,332372,144,21]);assert(kinds.every(x=>x>0));console.log({states,transitions,returned,paths,profiles,maxrank,kinds});
