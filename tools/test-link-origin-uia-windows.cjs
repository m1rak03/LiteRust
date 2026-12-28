'use strict';
// Isolated positive acceptance. This process owns the loopback listener and profile
// oracle; its child owns the disposable job, app window and actual UIA interactions.
const assert=require('node:assert/strict'),fs=require('node:fs'),os=require('node:os'),path=require('node:path');
const {createHash,randomBytes}=require('node:crypto'),{spawn}=require('node:child_process'),{once}=require('node:events');
const {createInterface}=require('node:readline');
const {servePositive,checkExact,checkProfile}=require('./link-origin-uia-fixture.cjs');
const {fixtureProfile}=require('./test-link-origin-operator-windows.cjs');
async function verifyProfile(root,base,name){
  // Wait for the normal deferred save, never write profile state on the candidate's behalf.
  const end=Date.now()+8000;
  for(;;)try{checkProfile(fixtureProfile(root),base,name);return;}catch(e){if(Date.now()>=end)throw e;await new Promise(r=>setTimeout(r,150));}
}
function driverArguments(exe,url,mode,env,platform){
  assert.ok(mode==='uia'||mode==='right-click','Unknown link-menu diagnostic mode');
  if(mode==='uia')return [exe,url];
  const valid={GITHUB_ACTIONS:'true',RUNNER_ENVIRONMENT:'github-hosted',RUNNER_OS:'Windows',GITHUB_REPOSITORY:'m1rak03/LiteRust',L22_RIGHT_CLICK_DIAGNOSTIC:'1',GITHUB_EVENT_NAME:'workflow_dispatch',GITHUB_REF:'refs/heads/dot/0.22.0-navigation'};
  assert.ok(platform==='win32'&&Object.entries(valid).every(([k,v])=>env[k]===v),'Right-click diagnostic requires explicit hosted Windows CI');
  return [exe,url,'--owned-right-click'];
}
async function main(mode='uia'){
  // The opt-in gates run before creating the ephemeral listener or candidate.
  driverArguments('','',mode,process.env,process.platform);
  assert.equal(process.platform,'win32','Real interactive Windows/WebView2 required');
  assert.equal(process.argv.length,5,'Expected candidate EXE, recorded candidate SHA256, and independently built UIA driver');
  const exe=fs.realpathSync.native(process.argv[2]),sha=process.argv[3].toLowerCase(),driver=fs.realpathSync.native(process.argv[4]);
  assert.equal(path.basename(exe),'literust-browser.exe');assert.equal(path.basename(driver),'literust-link-origin-uia.exe');assert.match(sha,/^[0-9a-f]{64}$/);
  const hash=createHash('sha256');for await(const c of fs.createReadStream(exe))hash.update(c);assert.equal(hash.digest('hex'),sha);
  const tmp=fs.realpathSync.native(os.tmpdir()),nonce=randomBytes(16).toString('hex'),prefix='literust-l22-uia-'+nonce+'-',title='L22-'+nonce.slice(0,12);
  const root=fs.mkdtempSync(path.join(tmp,prefix));let f,child,closed,timer,rl;
  try{
    f=await servePositive(nonce);
    const env={...process.env};for(const k of Object.keys(env))if(/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$/i.test(k))delete env[k];
    env.LOCALAPPDATA=root;
    child=spawn(driver,driverArguments(exe,f.base+'replacement',mode,env,process.platform),{env,stdio:['pipe','pipe','inherit'],windowsHide:true});
    closed=once(child,'close');closed.catch(()=>{});child.stdin.on('error',()=>{}); // exit/ack sequence is checked below
    timer=setTimeout(()=>child.kill(),150000);
    rl=createInterface({input:child.stdout,crlfDelay:Infinity});
    let phase=0;
    for await(const line of rl){
      const steps=['PREVIEW_CANCELLED','CONFIRMED','CLEAN_EXIT'];
      assert.equal(line,steps[phase],'unexpected or duplicate driver checkpoint');
      checkExact(f);
      if(phase<2){
        await verifyProfile(root,f.base,phase===0?null:title);checkExact(f);
        if(phase===0){console.log('Observed two native item invocations, ordered A/B preview, cancellation and no group in the disposable profile.');child.stdin.write('CONFIRM\n');}
        else{console.log('Observed exact approved A/B group; popup and source are outside.');child.stdin.end('CLOSE\n');}
      }
      phase++;
    }
    const [code,signal]=await closed;assert.equal(code,0,'real UIA driver did not complete');assert.equal(signal,null);assert.equal(phase,3,'incomplete native evidence');
    checkExact(f);checkProfile(fixtureProfile(root),f.base,title);
    console.log((mode==='right-click'?'PASS (separate synthetic pointer diagnostic): ':'PASS: ')+'owned WebView2 menu/custom items A+B, ordered preview, durable group after clean exit, four exact requests. EXE SHA256 '+sha);
  }catch(error){
    // Counts of known local synthetic paths only: distinguish no navigation
    // from an inaccessible/hidden loaded document, without logging URLs.
    if(f)console.error('Owned loopback receipts on failure: '+['replacement','popup','a','b'].map(route=>route+'='+f.hits.filter(x=>x===route).length).join(', ')+', rejected='+f.rejected);
    console.error('Owned host menu observations (not selection evidence): '+require('./link-origin-menu-evidence.cjs').fixtureStages(root));
    throw error;
  }finally{
    clearTimeout(timer);rl?.close();if(child?.pid && child.exitCode===null && child.signalCode===null){child.kill();await closed;}
    if(f)await f.close();assert.equal(fs.realpathSync.native(root),root);assert.equal(path.dirname(root),tmp);
    assert.ok(path.basename(root).startsWith(prefix));await fs.promises.rm(root,{recursive:true,force:true,maxRetries:10,retryDelay:250});
  }
}
if(require.main===module)main().catch(e=>{console.error(e.message);process.exitCode=1;});

module.exports={driverArguments,runRightClickDiagnostic:()=>main('right-click')};
