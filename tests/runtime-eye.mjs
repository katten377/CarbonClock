import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { mkdtemp, mkdir, rm, realpath, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { resolve, join, relative, isAbsolute, dirname } from "node:path";
import { createServer } from "node:net";
const exe=await realpath(resolve(process.argv[2]||""));
assert.ok(exe.toLowerCase().endsWith("carbonclock.exe"),"exact candidate executable required");
const temp=await realpath(tmpdir());
const root=await mkdtemp(join(temp,"CarbonClock-eye-QA-"));
const web=join(root,"webview"); await mkdir(web);
const server=createServer();
await new Promise(r=>server.listen(0,"127.0.0.1",r));
const port=server.address().port; await new Promise(r=>server.close(r));
const proc=spawn(exe,["--qa","--tray"],{cwd:dirname(exe),windowsHide:true,stdio:"ignore",env:{
  ...process.env,TEMP:root,TMP:root,WEBVIEW2_USER_DATA_FOLDER:web,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-address=127.0.0.1 --remote-debugging-port=${port}`
}});
const started=Date.now();
let browser,page,verifiedQA=false,spawnError;
proc.on("error",e=>{spawnError=e;});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
async function dispatch(op,data=null){
  assert.ok(verifiedQA || op==="get","refuse unverified QA mutation");
  let timer;
  try {return await Promise.race([
    page.evaluate(([op,data])=>window.__TAURI_INTERNALS__.invoke("dispatch",{op,data}),[op,data]),
    new Promise((_,reject)=>{timer=setTimeout(()=>reject(Error("QA IPC timeout: "+op)),5000)})
  ]);}
  finally{clearTimeout(timer);}
}
function verifyPortOwner(){
  const quote=s=>"'"+s.replaceAll("'","''")+"'";
  const ps=`$rootPid=${proc.pid}; $exe=${quote(exe)}; $web=${quote(web)}; $all=@(Get-CimInstance Win32_Process); $parent=@($all|Where-Object {$_.ProcessId -eq $rootPid -and $_.ExecutablePath -ieq $exe -and $_.CommandLine -match '--qa'}); if($parent.Count -ne 1){throw 'QA root identity'}; $listeners=@(Get-NetTCPConnection -LocalPort ${port} -State Listen); if(!$listeners.Count -or @($listeners|Where-Object {$_.LocalAddress -notin @('127.0.0.1','::1')}).Count){throw 'QA port not loopback-only'}; foreach($l in $listeners){$p=@($all|Where-Object {$_.ProcessId -eq $l.OwningProcess}); if($p.Count -ne 1 -or $p[0].CommandLine.IndexOf($web,[StringComparison]::OrdinalIgnoreCase) -lt 0){throw 'QA WebView folder mismatch'}; $cur=$p[0]; for($i=0;$i -lt 20 -and $cur.ProcessId -ne $rootPid;$i++){$cur=@($all|Where-Object {$_.ProcessId -eq $cur.ParentProcessId})[0]; if(!$cur){throw 'QA process ancestry mismatch'}}; if($cur.ProcessId -ne $rootPid){throw 'QA port owner not descendant'}}; 'verified'`;
  assert.equal(execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command",ps],{windowsHide:true,encoding:"utf8",timeout:10000}).trim(),"verified");
}
async function until(pred, timeout, label){
  const limit=Date.now()+timeout;
  while(Date.now()<limit){
    assert.equal(proc.exitCode,null,"QA process unexpectedly exited");
    const s=await dispatch("get"); if(pred(s))return s; await sleep(200);
  }
  throw Error("Timeout: "+label);
}
function ownCover(kill=false){
  const ps=`$rootPid=${proc.pid}; $exe='${exe.replaceAll("'","''")}'; $p=@(Get-CimInstance Win32_Process -Filter "ParentProcessId = $rootPid" | Where-Object { $_.ExecutablePath -ieq $exe -and $_.CommandLine -match '--cover' }); if($p.Count -gt 1){throw 'Ambiguous QA child'}; if($p.Count -eq 1){if($${kill?"true":"false"}){Stop-Process -Id $p[0].ProcessId -ErrorAction Stop}; Write-Output $p[0].ProcessId}`;
  return Number(execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command",ps],{windowsHide:true,encoding:"utf8"}).trim())||0;
}
try{
  let ownerVerified=false;
  for(let i=0;i<12;i++){
    if(spawnError)throw spawnError; assert.equal(proc.exitCode,null);
    try {
      if((await stat(join(root,"CarbonClock-QA","clock.sqlite"))).size>0) {
        verifyPortOwner();ownerVerified=true;break;
      }
    } catch {await sleep(300)}
  }
  assert.ok(ownerVerified,"could not verify QA-only loopback endpoint and database");
  browser=await chromium.connectOverCDP(`http://127.0.0.1:${port}`,{timeout:5000});
  assert.ok(browser,"QA WebView2 CDP unavailable");
  for(let i=0;i<40&&!page;i++){
    page=browser.contexts().flatMap(c=>c.pages()).find(p=>p.url().includes("tauri.localhost")&&!p.url().includes("?mini"));
    if(!page)await sleep(250);
  }
  assert.ok(page,"QA Tauri main page unavailable");
  await page.waitForFunction(()=>window.__TAURI_INTERNALS__?.invoke);
  verifyPortOwner();
  assert.ok((await stat(join(root,"CarbonClock-QA","clock.sqlite"))).size>0,"fresh isolated QA database required");
  const initial=await dispatch("get");
  assert.equal(initial.qa,true,"refuse to touch production instance");
  assert.equal(initial.current,null);assert.equal(initial.profile.subjects.length,0);
  verifiedQA=true;
  const prefs={...initial.profile.prefs,eyes:true,pomo:false,interval:1,seconds:12,muted:false,rules:[],show_end:true};
  await dispatch("profile",{ver:initial.ver,value:{...initial.profile,prefs}});
  const t0=Date.now();
  const first=await until(s=>s.rest?.eye&&!s.current,75_000,"background eye break");
  assert.ok(Date.now()-t0>=55_000);
  let child=0;
  for(let i=0;i<10&&!child;i++){child=ownCover();if(!child)await sleep(100)}
  assert.ok(child,"no actual isolated native cover child");
  assert.equal(ownCover(true),child,"only exact QA child terminated");
  const failed=await until(s=>s.retrying&&!s.rest&&s.notice==="cover",6000,"cover failure retained");
  assert.ok(failed.next>0 && failed.next<=30_000);
  console.log("PASS real background break opened without a study session; terminating QA-only child retained retry");
  const retried=await until(s=>s.rest?.eye&&s.rest.id!==first.rest.id,40_000,"native retry");
  assert.ok(retried.rest.eye);
  const recovered=await until(s=>!s.rest&&!s.retrying&&s.next>50_000&&s.notice!=="cover",18_000,"confirmed retry complete");
  assert.equal(recovered.current,null);
  console.log("PASS retry completed naturally, notice cleared, next interval restored");
  const second=await until(s=>s.rest?.eye&&s.rest.id!==retried.rest.id,75_000,"repeated background eye break");
  assert.ok(second.rest.eye);
  await until(s=>!s.rest&&!s.retrying&&s.next>50_000,18_000,"second confirmed completion");
  console.log("PASS repeated real background break, no keyboard automation, no study session");
  console.log("QA elapsed ms="+(Date.now()-started));
}finally{
  if(verifiedQA && page && proc.exitCode===null){try{await Promise.race([dispatch("exit"),sleep(1500)])}catch{}}
  await Promise.race([new Promise(r=>proc.once("exit",r)),sleep(2500)]);
  if(proc.exitCode===null){proc.kill();await sleep(500)}
  if(verifiedQA) await Promise.race([browser?.close().catch(()=>{}),sleep(1500)]);
  const rel=relative(temp,await realpath(root));
  assert.ok(rel.startsWith("CarbonClock-eye-QA-")&&!rel.includes("..")&&!isAbsolute(rel));
  try{await rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:200});}catch(e){console.warn("QA temp cleanup:",String(e))}
}
