'use strict';
// Native #4 gate on two independent disposable Windows/WebView2 processes.
// No remote site, browser debug listener, global input, or existing profile.
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path'),os=require('node:os');
const {spawn}=require('node:child_process'),{once}=require('node:events'),{randomBytes}=require('node:crypto');
const {fixtureServer,variants}=require('./snapshot-fixture.cjs');
async function run(){
 assert.equal(process.platform,'win32','Real Windows/WebView2 required');
 assert.equal(process.argv.length,3);
 const exe=fs.realpathSync(process.argv[2]),parent=fs.realpathSync(os.tmpdir()),nonce=randomBytes(16).toString('hex');
 const host=await fixtureServer(nonce);
 let snapshot=null,firstPid=null;
 try{
  for(const phase of ['snapshot','snapshot-reopen']){
   const prefix='literust-wf-'+nonce+'-'+phase+'-',root=fs.mkdtempSync(path.join(parent,prefix));
   let failed=null;
   try{
    const env={...process.env};
    for(const key of Object.keys(env))if(/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$/i.test(key))delete env[key];
    Object.assign(env,{LOCALAPPDATA:root,LITERUST_WF_NONCE:nonce,LITERUST_WF_PHASE:phase,LITERUST_WF_PORT:String(host.port)});
    const child=spawn(exe,['--session-self-test','navigation-workflows'],{env,stdio:['pipe','ignore','pipe'],windowsHide:false});
    let stderr='';child.stderr.on('data',v=>{stderr=(stderr+v).slice(-4096);});
    // The only relay is the exact bounded protected primary from THIS run.
    child.stdin.on('error',()=>{});child.stdin.end(phase==='snapshot-reopen'?snapshot:undefined);
    if(phase==='snapshot')firstPid=child.pid;
    const timer=setTimeout(()=>child.kill(),150000);
    let code;try{[code]=await once(child,'close')}finally{clearTimeout(timer);}
    if(phase==='snapshot-reopen')assert.notEqual(child.pid,firstPid,'Expected distinct native process');
    const report=path.join(root,'workflow.log'),log=fs.existsSync(report)?fs.readFileSync(report,'utf8'):'No native report';
    assert.equal(code,0,phase+' failed; exact HTTP documents: '+JSON.stringify(host.hits)+'\n'+log+'\n'+stderr);
    assert.ok(log.trimEnd().endsWith('PASS '+phase),log);
    assert.deepEqual(host.rejected,[],'Unexpected local HTTP route, method or owner');
    assert.deepEqual(host.hits,phase==='snapshot'?['saved']:variants,'Unexpected exact URL loads');
    if(phase==='snapshot'){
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
run().catch(err=>{console.error(err);process.exitCode=1;});
