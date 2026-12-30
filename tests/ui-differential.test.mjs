import assert from 'node:assert/strict';
import {until,hhmm,localDay} from '../src/lib.ts';
import {aggregate,combineAggregates,bounds,validDay,shift,monday,date} from '../src/stats.js';
// independent minute-by-minute model via precomputed civil-day membership.
let seed=20261230; const rnd=lim=>{seed=(Math.imul(seed,1664525)+1013904223)|0;return (seed>>>0)%lim;};
let blockedCount=0,allCases=0;
for(let run=0;run<3500;run++){
 const d=new Date(2026,11,30 + rnd(20)-10,rnd(24),rnd(60));
 const rules=[];for(let i=0,n=rnd(50);i<n;i++){
  const start=rnd(1440),end=(start+1+rnd(1439))%1440;
  if(rnd(2))rules.push({enabled:!!rnd(4),days:Array.from({length:7},(_,k)=>k).filter(()=>rnd(3)===0),start,end});
  else{ const x=new Date(d);x.setDate(x.getDate()+rnd(11)-2);rules.push({enabled:!!rnd(4),date:localDay(x),days:[],start,end}); }
 }
 const mins=new Uint8Array(10081);
 const t=d.getHours()*60+d.getMinutes();
 for(let k=-1;k<=8;k++) {
  const day=new Date(d);day.setDate(d.getDate()+k);
  for(const r of rules){if(!r.enabled || (r.date ? r.date!==localDay(day):!r.days.includes((day.getDay()+6)%7)))continue;
   const start=k*1440+r.start-t,end=k*1440+r.end+(r.end<r.start?1440:0)-t;
   if(end>0&&start<mins.length)mins.fill(1,Math.max(0,start),Math.min(mins.length,end));
  }
 }
 const empty=mins.indexOf(0);const expected=empty>0&&empty<10080?hhmm((t+empty)%1440):'';
 assert.equal(until({rules},d),expected,JSON.stringify({d,rules}));
 if(mins[0])blockedCount++;allCases++;
}
console.log('PASS independent minute model schedule intervals',allCases,'cases',blockedCount,'blocked');
// brute-force maps for randomized histories, validated against cached aggregate composition
let cases=0;
for(let run=0;run<1000;run++){
 const base='2026-12-01',rows=[];for(let i=0,n=1+rnd(20);i<n;i++){
  const segments=[];for(let j=0,m=1+rnd(8);j<m;j++)segments.push({date:shift(base,rnd(62)),ms:rnd(10000000),start:Date.now(),offset:rnd(80000)-40000});
  rows.push({subject:String(rnd(5)),recovered:!!rnd(2),segments});
 }
 const first=shift(base,rnd(40)),last=shift(first,rnd(21));const detail=shift(base,rnd(62));const filter=rnd(3)?[String(rnd(5)),String(rnd(5))]:null;
 const all=aggregate(rows,filter,first,last,detail);
 let brute=0,day=0;for(const s of rows.filter(s=>filter===null||filter.includes(s.subject)))for(const x of s.segments){if(x.date>=first&&x.date<=last)brute+=x.ms;if(x.date===detail)day+=x.ms;}
 assert.equal(all.total,brute);assert.equal(all.detail.reduce((n,x)=>n+x.ms,0),day);
 assert.deepEqual(combineAggregates(aggregate(rows.slice(0,1),filter,first,last,detail),aggregate(rows.slice(1),filter,first,last,detail)),all);cases++;
}
console.log('PASS independent randomized aggregate differential',cases,'cases');
let days=0;for(let d='1600-01-01';d<'2000-01-01';d=shift(d,1)){
 assert(validDay(d));const b=bounds(d,'week');assert(b[0]<=d&&d<=b[1]);assert.equal(date(b[0]).getUTCDay(),1);assert.equal(date(b[1]).getUTCDay(),0);
 const m=bounds(d,'month');assert(m[0]<=d&&d<=m[1]);assert.equal(m[0].slice(0,7),m[1].slice(0,7));days++;
}
console.log('PASS complete Gregorian 400-year calendar cycle',days,'dates');
