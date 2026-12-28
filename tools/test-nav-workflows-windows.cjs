'use strict';
// Independent real Windows/WebView2 acceptance phases; each app process starts in
// a different EMPTY local profile root. No OS-wide input or remote debug port.
const assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), os = require('node:os');
const http = require('node:http');
const {once}=require('node:events'), {spawn}=require('node:child_process'), {randomBytes}=require('node:crypto');
const {layoutRoute,layoutDocument,verifyLayoutHits}=require('./checkpoint-layout-fixture.cjs');
const documents={
  'decision-b':'<title>Fixture second source</title><main id="decision-document">Fixture second source</main>',
  form:'<title>Fixture form</title><textarea id="draft" aria-label="Fixture draft"></textarea>',
  scroll:'<title>Fixture scroll</title><main id="long" style="height:9000px">Scroll fixture</main>',
  evidence:'<title>Fixture evidence</title><p>Unselected prefix</p><p><span id="quotation">Bluejayquartz</span></p><p>Unselected suffix</p>'
};
function phasesFor(name='all'){
  const choices={decision:['decision','decision-reopen'],work:['work','reopen'],smart:['smart'],checkpoint:['checkpoint','layout'],evidence:['evidence']};
  if(name==='all')return Object.values(choices).flat();
  if(name==='layout')return ['layout'];
  if(!Object.hasOwn(choices,name))throw new Error('Expected decision, work, smart, checkpoint, layout, evidence or all');
  return choices[name];
}
async function fixtureServer(nonce,phase,decisionOpen=()=>false){
  if(!/^[a-f0-9]{32}$/.test(nonce))throw new Error('Invalid nonce');
  const allowed=phase==='decision'?['decision-a','decision-b']:({smart:['form'],checkpoint:['scroll'],evidence:['evidence']})[phase]||[],hits=[];
  const s=http.createServer((req,res)=>{
    const route=phase==='layout'?layoutRoute(req.url,nonce):allowed.find(key=>req.url==='/'+nonce+'/'+key);
    if(!route||req.method!=='GET'||req.headers.host!=='127.0.0.1:'+s.address().port){res.writeHead(404).end();return;}
    // Every valid source attempt is counted, even if it arrived during creation,
    // restore or cancel. Never return a document before the exact owner command.
    if(phase==='decision'&&(route!=='decision-b'||!decisionOpen())){
      hits.push('blocked:'+route);res.writeHead(409).end();return;
    }
    hits.push(route);
    res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store',
      'Content-Security-Policy':"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"});
    // First document accepts a real selection at the top. The independently
    // reopened document must actually scroll to disclose the same quotation.
    const spacer=route==='evidence'&&hits.length===2?'<div style="height:1600px"></div>':'';
    res.end('<!doctype html><meta charset="utf-8">'+spacer+(phase==='layout'?layoutDocument(route):documents[route]));
  });
  s.listen(0,'127.0.0.1');await once(s,'listening');
  return {port:s.address().port,hits,async close(){const done=new Promise(resolve=>s.close(resolve));s.closeAllConnections();await done;}};
}
async function run(){
  assert.equal(process.platform,'win32','Real Windows/WebView2 required');
  assert.ok(process.argv.length===3||process.argv.length===4);
  const exe=fs.realpathSync(process.argv[2]),parent=fs.realpathSync(os.tmpdir());
  const nonce=randomBytes(16).toString('hex');
  let snapshot=null, decisionSnapshot=null, firstDecisionPid=null, decisionHost=null, openReceipt=null;
  try {
  for(const phase of phasesFor(process.argv[3])){
    const prefix='literust-wf-'+nonce+'-'+phase+'-',root=fs.mkdtempSync(path.join(parent,prefix));
    const decision=phase==='decision'||phase==='decision-reopen';
    if(phase==='decision')decisionHost=await fixtureServer(nonce,'decision',()=>openReceipt!==null&&fs.existsSync(openReceipt));
    if(phase==='decision-reopen')openReceipt=path.join(root,'decision-open.receipt');
    const host=decision?decisionHost:await fixtureServer(nonce,phase);
    try {
      const env={...process.env};
      for(const key of Object.keys(env))if(/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$/i.test(key))delete env[key];
      Object.assign(env,{LOCALAPPDATA:root,LITERUST_WF_NONCE:nonce,LITERUST_WF_PHASE:phase,LITERUST_WF_PORT:String(host.port)});
      const child=spawn(exe,['--session-self-test','navigation-workflows'],{env,stdio:['pipe','ignore','pipe'],windowsHide:false});
      // Only the first verified, bounded, primary snapshot from THIS run. No user-supplied input path.
      child.stdin.on('error',()=>{});child.stdin.end(phase==='reopen'?snapshot:phase==='decision-reopen'?decisionSnapshot:undefined);
      if(phase==='decision')firstDecisionPid=child.pid;
      let stderr='';child.stderr.on('data',v=>{stderr=(stderr+v).slice(-4096);});
      const timer=setTimeout(()=>child.kill(),150000);
      let code;try{[code]=await once(child,'close')}finally{clearTimeout(timer)}
      const report=path.join(root,'workflow.log'),log=fs.existsSync(report)?fs.readFileSync(report,'utf8'):'No native report';
      assert.equal(code,0,phase+' failed; owned HTTP routes: '+JSON.stringify(host.hits)+'\n'+log+'\n'+stderr);
      assert.ok(log.trimEnd().endsWith('PASS '+phase),log);
      if(phase==='decision-reopen')assert.notEqual(child.pid,firstDecisionPid,'Expected a distinct native process');
      if(phase==='layout')verifyLayoutHits(host.hits);
      else assert.deepEqual(host.hits,({decision:[],'decision-reopen':['decision-b'],work:[],reopen:[],smart:['form'],checkpoint:['scroll','scroll','scroll'],evidence:['evidence','evidence','evidence']})[phase],'Unexpected actual document loads for '+phase);
      if(phase==='work'||phase==='decision'){
        const file=path.join(root,'LiteRustBrowser','browser-data.json');
        assert.equal(fs.realpathSync(file),file);
        assert.ok(fs.statSync(file).size>0&&fs.statSync(file).size<1024*1024);
        const bytes=fs.readFileSync(file);if(phase==='work')snapshot=bytes;else decisionSnapshot=bytes;assert.ok(bytes.subarray(0,15).equals(Buffer.from('LiteRustDPAPI1\0')));
      }
      console.log(log.trimEnd()+'; owned HTTP documents: '+host.hits.length);
    }finally{
      if(!decision)await host.close();
      if(fs.realpathSync(root)!==root||path.dirname(root)!==parent||!path.basename(root).startsWith(prefix))throw new Error('Refusing unexpected cleanup');
      await fs.promises.rm(root,{recursive:true,force:true,maxRetries:15,retryDelay:300});
    }
  }
  }finally{if(decisionHost)await decisionHost.close();}
}
module.exports={phasesFor,fixtureServer};
if(require.main===module)run().catch(e=>{console.error(e);process.exitCode=1});
