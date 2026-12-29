'use strict';
// Hosted-only wrapper for the existing, unchanged owned loopback native download
// scenario. No browser profile, public site, real user download or release.
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const {spawnSync}=require('node:child_process');
const {hosted}=require('./test-native-hint-transition-windows.cjs');
const MAX=32768;
const U64=18446744073709551615n;
const SIZE=8388608n;

function eligibleEnvironment(env){
 return hosted(env)&&['push','workflow_dispatch'].includes(env.GITHUB_EVENT_NAME)&&env.LITERUST_DOWNLOAD_CONTROL_GATE==='1';
}
function fixtureEnv(parent,root){
 const env={...parent};
 for(const name of Object.keys(env)){
  if(/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$|^(https?|all|no|ftp)_proxy$|^NODE_(OPTIONS|PATH)$/i.test(name))delete env[name];
 }
 return Object.assign(env,{LOCALAPPDATA:root,LITERUST_TEST_TEMP:root});
}
function u64(s){
 assert(/^(0|[1-9]\d{0,19})$/.test(s));
 const n=BigInt(s);assert(n<=U64);return n;
}
function transition(line,status,flags){
 const m=/^transition: ([1-9]\d{0,19}) (Paused|Running|Completed|Cancelled) DownloadProgress \{ received: (\d{1,20}), total: (None|Some\(\d{1,20}\)), can_pause: (true|false), can_resume: (true|false), can_cancel: (true|false) \}, reason=(None|Some\(-?\d{1,10}\))$/.exec(line);
 assert(m,'Missing or malformed native transition');assert.equal(m[2],status);
 assert.deepEqual(m.slice(5,8),flags);
 const id=u64(m[1]),received=u64(m[3]),total=m[4]==='None'?null:u64(m[4].slice(5,-1));
 let reason=null;
 if(m[8]!=='None'){
  const raw=m[8].slice(5,-1);assert(/^(0|-?[1-9]\d{0,9})$/.test(raw),'Malformed interrupt reason');
  reason=BigInt(raw);assert(reason>=-2147483648n&&reason<=2147483647n,'Interrupt reason outside native i32');
 }
 return {id,received,total,reason};
}
function verifyReceipt(text){
 assert(typeof text==='string' && Buffer.byteLength(text)>0&&Buffer.byteLength(text)<=MAX);
 const l=text.replace(/\r\n/g,'\n').replace(/\n$/,'').split('\n');
 assert.equal(l.length,13);
 assert.equal(l[0],'phase 0: true');
 const paused=transition(l[1],'Paused',['false','true','true']);
 assert.equal(l[2],'phase 1: true');
 const running=transition(l[3],'Running',['true','false','true']);
 assert.equal(l[4],'phase 2: true');
 const completed=transition(l[5],'Completed',['false','false','false']);
 assert.equal(paused.id,running.id);assert.equal(running.id,completed.id);
 assert.equal(completed.received,SIZE);assert.equal(completed.total,SIZE);
 // The fixture requires the terminal operation to have left the manager.
 // interrupt_reason returns None when operation(id) is absent.
 assert.equal(completed.reason,null);
 assert.equal(l[6],'completed: active=0, retained=false, received=8388608, total=Some(8388608), file=true');
 assert.equal(l[7],'phase 3: true');assert.equal(l[8],'phase 4: true');
 const cancelled=transition(l[9],'Cancelled',['false','false','false']);
 assert.notEqual(cancelled.id,completed.id);assert.equal(cancelled.reason,null);
 assert.equal(l[10],'phase 5: true');
 assert.equal(l[11],'PASS: native byte progress events reach the manager without polling');
 assert.equal(l[12],'PASS: native pause, resume, completion, cancellation and callback cleanup');
 return true;
}
async function run(exeArg){
 assert.equal(process.platform,'win32');assert(eligibleEnvironment(process.env),'Only exact hosted preview is allowed');
 const exe=fs.realpathSync(exeArg);
 assert.equal(path.basename(exe),'literust-browser.exe');
 const parent=fs.realpathSync(process.env.RUNNER_TEMP),root=fs.mkdtempSync(path.join(parent,'literust-download-control-'));
 try{
  // Preserve the old fixture unchanged: it owns a nested fresh UDF, loopback
  // listener, bytes server, 30s Rust/40s launcher deadlines and file/cleanup checks.
  const result=spawnSync(process.execPath,[path.join(__dirname,'test-downloads-windows.cjs'),exe],{
   env:fixtureEnv(process.env,root),windowsHide:true,encoding:'utf8',maxBuffer:MAX,timeout:75000
  });
  if(result.error||result.status!==0||result.signal){
   // Bounded fixture-only diagnostics; no failed or partial log can pass.
   throw new Error('Owned native download fixture failed: '+String(result.error?.message||result.signal||result.status).slice(0,256)+'\n'+String(result.stderr||'').slice(-1024));
  }
  verifyReceipt(result.stdout);
  console.log(result.stdout.trimEnd());
 }finally{
  const resolved=fs.realpathSync(root);
  assert.equal(path.dirname(resolved),parent);assert(path.basename(resolved).startsWith('literust-download-control-'));
  await fs.promises.rm(resolved,{recursive:true,force:true,maxRetries:6,retryDelay:300});
 }
}
module.exports={verifyReceipt,eligibleEnvironment,fixtureEnv};
if(require.main===module)run(process.argv[2]).catch(e=>{console.error(String(e.message).slice(0,1536));process.exitCode=1;});
