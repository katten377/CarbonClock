import test from "node:test";
import assert from "node:assert/strict";
import {historyLoader} from "../src/history-loader.ts";
const flush=()=>new Promise(resolve=>setImmediate(resolve));
test("failed history fetch retries same revision but not every tick",async()=>{
  let t=0,calls=0,rows=[];
  const refresh=historyLoader(async()=>++calls===1?undefined:["new"],v=>rows=v,()=>t);
  refresh(1); await flush(); refresh(1); assert.equal(calls,1);
  t=3000;refresh(1);await flush();assert.deepEqual(rows,["new"]);refresh(1);assert.equal(calls,2);
});
test("late history response is discarded after newer revision",async()=>{
  let done, calls=0, rows=[];
  const refresh=historyLoader(()=>++calls===1?new Promise(r=>done=r):Promise.resolve(["new"]),v=>rows=v);
  refresh(1);refresh(2);done(["old"]);await flush();assert.deepEqual(rows,[]);
  refresh(2);await flush();assert.deepEqual(rows,["new"]);
});
