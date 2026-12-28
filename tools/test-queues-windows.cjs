'use strict';
// Native #25/#29/#30 gate on two independent disposable Windows/WebView2 processes.
// No remote site, browser debug listener, global input, or existing profile.
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path'),os=require('node:os');
const {spawn}=require('node:child_process'),{once}=require('node:events'),{randomBytes}=require('node:crypto');
// Local calendar, not UTC and not a fake native clock.
function localEpoch(){return new Date(2002,0,1,1,1,1).valueOf()/1000;}
function queueServer(nonce,hasReceipt){
 if(!/^[0-9a-f]{32}$/.test(nonce)||typeof hasReceipt!=='function')throw new Error('Unexpected synthetic configuration');
 const http=require('node:http'),route='/'+nonce+'/reading-twelve',hits=[],rejected=[];
 const server=http.createServer((req,res)=>{
  if(req.method!=='GET'||req.url!==route||req.headers.host!=='127.0.0.1:'+server.address().port){
   rejected.push('foreign');res.writeHead(404).end();return;
  }
  if(hits.length||!hasReceipt()){rejected.push('early-or-repeat');res.writeHead(409).end();return;}
  hits.push('reading-twelve');res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store',
   'Content-Security-Policy':"default-src 'none'; img-src data:; base-uri 'none'; form-action 'none'"});
  res.end('<!doctype html><meta charset="utf-8"><title>Fixture reading two</title><link rel="icon" href="data:,"><main id="queue-fixture">Only explicit reading open</main>');
 });
 return (async()=>{
  server.listen(0,'127.0.0.1');await once(server,'listening');
  return {port:server.address().port,hits,rejected,async close(){const done=new Promise(r=>server.close(r));server.closeAllConnections();await done;}};
 })();
}
async function run(){
 assert.equal(process.platform,'win32','Real Windows/WebView2 required');
 assert.equal(process.argv.length,3);
 const exe=fs.realpathSync(process.argv[2]),parent=fs.realpathSync(os.tmpdir()),nonce=randomBytes(16).toString('hex');
 let receipt=null;
 const host=await queueServer(nonce,()=>receipt!==null&&fs.existsSync(receipt));
 let snapshot=null,firstPid=null;
 try{
  for(const phase of ['queue','queue-reopen']){
   const prefix='literust-wf-'+nonce+'-'+phase+'-',root=fs.mkdtempSync(path.join(parent,prefix));
   let failed=null;
   if(phase==='queue-reopen')receipt=path.join(root,'queue-open.receipt');
   try{
    const env={...process.env};
    for(const key of Object.keys(env))if(/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$/i.test(key))delete env[key];
    Object.assign(env,{LOCALAPPDATA:root,LITERUST_WF_NONCE:nonce,LITERUST_WF_PHASE:phase,LITERUST_WF_PORT:String(host.port),LITERUST_QUEUE_LOCAL_EPOCH:String(localEpoch())});
    const child=spawn(exe,['--session-self-test','navigation-workflows'],{env,stdio:['pipe','ignore','pipe'],windowsHide:false});
    let stderr='';child.stderr.on('data',v=>{stderr=(stderr+v).slice(-4096);});
    // The only relay is the exact bounded protected primary from THIS run.
    child.stdin.on('error',()=>{});child.stdin.end(phase==='queue-reopen'?snapshot:undefined);
    if(phase==='queue')firstPid=child.pid;
    const timer=setTimeout(()=>child.kill(),150000);
    let code;try{[code]=await once(child,'close')}finally{clearTimeout(timer);}
    if(phase==='queue-reopen')assert.notEqual(child.pid,firstPid,'Expected distinct native process');
    const report=path.join(root,'workflow.log'),log=fs.existsSync(report)?fs.readFileSync(report,'utf8'):'No native report';
    assert.equal(code,0,phase+' failed; exact HTTP documents: '+JSON.stringify(host.hits)+'; rejected: '+JSON.stringify(host.rejected)+'\n'+log+'\n'+stderr);
    assert.ok(log.trimEnd().endsWith('PASS '+phase),log);
    assert.deepEqual(host.rejected,[],'Unexpected local HTTP route, method or owner');
    assert.deepEqual(host.hits,phase==='queue'?[]:['reading-twelve'],'Unexpected exact URL loads');
    if(phase==='queue'){
     const file=path.join(root,'LiteRustBrowser','browser-data.json');
     assert.equal(fs.realpathSync(file),file);
     assert.ok(fs.statSync(file).size>0&&fs.statSync(file).size<1024*1024);
     snapshot=fs.readFileSync(file);
     assert.ok(snapshot.subarray(0,15).equals(Buffer.from('LiteRustDPAPI1\0')));
    }
    console.log(log.trimEnd()+'; owned HTTP documents: '+host.hits.length);
   }catch(err){failed=err;throw err;}
   finally{
    try{
     if(fs.realpathSync(root)!==root||path.dirname(root)!==parent||!path.basename(root).startsWith(prefix))throw new Error('Refusing unexpected cleanup');
     await fs.promises.rm(root,{recursive:true,force:true,maxRetries:15,retryDelay:300});
    }catch(err){
     if(!failed)throw err;
     console.error('Disposable root cleanup failed after native primary failure: '+(err.code||err.name));
    }
   }
  }
 }finally{await host.close();}
}
module.exports={queueServer,localEpoch};
if(require.main===module)run().catch(err=>{console.error(err);process.exitCode=1;});
