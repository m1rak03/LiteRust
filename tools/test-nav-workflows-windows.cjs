'use strict';
// Independent real Windows/WebView2 acceptance phases; each app process starts in
// a different EMPTY local profile root. No OS-wide input or remote debug port.
const assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), os = require('node:os');
const http = require('node:http');
const {once}=require('node:events'), {spawn}=require('node:child_process'), {randomBytes}=require('node:crypto');
const {layoutRoute,layoutDocument,verifyLayoutHits}=require('./checkpoint-layout-fixture.cjs');
const livePhases=['live-present','live-missing','live-unknown'];
const documents={
  'decision-b':'<title>Fixture second source</title><main id="decision-document">Fixture second source</main>',
  goal:'<title>Fixture goal</title><main id="goal-document">Owned goal tab</main>',
  form:'<title>Fixture form</title><textarea id="draft" aria-label="Fixture draft"></textarea>',
  scroll:'<title>Fixture scroll</title><main id="long" style="height:9000px">Scroll fixture</main>',
  evidence:'<title>Fixture evidence</title><p>Unselected prefix</p><p><span id="quotation">Bluejayquartz</span></p><p>Unselected suffix</p>'
};
function phasesFor(name='all'){
  const choices={decision:['decision','decision-reopen'],work:['work','reopen'],goal:['goal','goal-reopen'],smart:['smart'],checkpoint:['checkpoint','layout'],'checkpoint-copy':['context-copy'],evidence:['evidence'],live:livePhases};
  if(name==='all')return Object.values(choices).flat();
  if(name==='layout')return ['layout'];
  if(name==='performance-lab')return ['performance-lab']; // Manual, never implicitly part of all.
  if(name==='performance-lab-many')return ['performance-lab-many']; // Separate manual owned fixture.
  if(name==='cold-restore')return ['cold-restore']; // Separate explicit opt-in; never in all.
  if(!Object.hasOwn(choices,name))throw new Error('Expected decision, work, goal, smart, checkpoint, checkpoint-copy, layout, evidence, live, performance-lab, performance-lab-many, cold-restore or all');
  return choices[name];
}
async function fixtureServer(nonce,phase,decisionOpen=()=>false,liveConsent=()=>null){
  if(!/^[a-f0-9]{32}$/.test(nonce))throw new Error('Invalid nonce');
  const allowed=phase==='decision'?['decision-a','decision-b']:({goal:['goal'],smart:['form'],checkpoint:['scroll'],'context-copy':['scroll'],evidence:['evidence']})[phase]||[],hits=[];
  const s=http.createServer((req,res)=>{
    if(phase==='cold-restore'){if(hits.length<4)hits.push('unexpected');res.writeHead(404).end();return;}
    if(phase==='performance-lab-many'){if(!hits.length)hits.push('unexpected');res.writeHead(404).end();return;}
    if(livePhases.includes(phase)){
      const domain='revisit-'+nonce+'.fixture.invalid';
      if(req.headers.host!==domain||req.url!=='/live-story'||req.method!=='GET'){res.writeHead(404).end();return;}
      const action=['initial','reload','navigate'][hits.length];
      if(!action||(action!=='initial'&&liveConsent()!==action)){
        hits.push('blocked');res.writeHead(409).end();return;
      }
      hits.push(action);
      const revised=action==='navigate',missing=revised&&phase==='live-missing',outside=revised&&phase==='live-unknown';
      res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store',
        'Content-Security-Policy':"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"});
      res.end('<!doctype html><meta charset="utf-8"><title>Fixture live bookmark</title><main><p>Fixture '+action+'</p>'+
        (outside?'<div style="height:1800px"></div>':'')+
        '<p><span id="quotation">'+(missing?'Amberquartz':'Bluejayquartz')+'</span></p></main>');
      return;
    }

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
  let snapshot=null, goalSnapshot=null, goalHost=null, firstGoalPid=null, decisionSnapshot=null, firstDecisionPid=null, decisionHost=null, openReceipt=null;
  try {
  for(const phase of phasesFor(process.argv[3])){
    const prefix='literust-wf-'+nonce+'-'+phase+'-',root=fs.mkdtempSync(path.join(parent,prefix));
    const decision=phase==='decision'||phase==='decision-reopen';
    if(phase==='decision')decisionHost=await fixtureServer(nonce,'decision',()=>openReceipt!==null&&fs.existsSync(openReceipt));
    if(phase==='decision-reopen')openReceipt=path.join(root,'decision-open.receipt');
    const goal=phase==='goal'||phase==='goal-reopen';
    if(phase==='goal')goalHost=await fixtureServer(nonce,'goal');
    const live=livePhases.includes(phase),many=phase==='performance-lab-many',cold=phase==='cold-restore';
    const consent=()=>fs.existsSync(path.join(root,'live-navigate.receipt'))?'navigate':fs.existsSync(path.join(root,'live-reload.receipt'))?'reload':null;
    const host=decision?decisionHost:goal?goalHost:await fixtureServer(nonce,phase,()=>false,consent);
    const priorGoalHits=goal?host.hits.length:0;
    try {
      const env={...process.env};
      for(const key of Object.keys(env))if(/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$/i.test(key)||((live||many||cold)&&/^(https?|all|no|ftp)_proxy$/i.test(key)))delete env[key];
      Object.assign(env,{LOCALAPPDATA:root,LITERUST_WF_NONCE:nonce,LITERUST_WF_PHASE:phase,LITERUST_WF_PORT:String(host.port)});
      if(cold)env.LITERUST_WF_COLD_RESTORE='1';
      const child=spawn(exe,['--session-self-test','navigation-workflows'],{env,stdio:['pipe','ignore','pipe'],windowsHide:false});
      // Only the first verified, bounded, primary snapshot from THIS run. No user-supplied input path.
      child.stdin.on('error',()=>{});child.stdin.end(phase==='reopen'?snapshot:phase==='decision-reopen'?decisionSnapshot:phase==='goal-reopen'?goalSnapshot:undefined);
      if(phase==='decision')firstDecisionPid=child.pid;
      if(phase==='goal')firstGoalPid=child.pid;
      let stderr='';child.stderr.on('data',v=>{stderr=(stderr+v).slice(-4096);});
      const timer=setTimeout(()=>child.kill(),many?240000:150000);
      let code;try{[code]=await once(child,'close')}finally{clearTimeout(timer)}
      const report=path.join(root,'workflow.log');
      if(cold&&fs.existsSync(report)){
        const stat=fs.lstatSync(report);
        assert.ok(stat.isFile()&&stat.size<=32768,'Missing or oversized regular cold restore native report');
      }
      const log=fs.existsSync(report)?fs.readFileSync(report,'utf8'):'No native report';
      assert.equal(code,0,many?'many-Lab failed; owned HTTP requests: '+host.hits.length+'\n'+log:phase+' failed; owned HTTP routes: '+JSON.stringify(host.hits)+'\n'+log+'\n'+stderr);
      assert.ok(log.trimEnd().endsWith('PASS '+phase),log);
      if(phase==='decision-reopen')assert.notEqual(child.pid,firstDecisionPid,'Expected a distinct native process');
      if(phase==='goal-reopen')assert.notEqual(child.pid,firstGoalPid,'Expected distinct native goal process');
      if(goal)assert.deepEqual(host.hits.slice(priorGoalHits),phase==='goal'?['goal','goal']:['goal'],'Unexpected owned goal loads');
      else if(live)assert.deepEqual(host.hits,['initial','reload','navigate'],'Unexpected live bookmark document loads');
      else if(phase==='layout')verifyLayoutHits(host.hits);
      else assert.deepEqual(host.hits,({'performance-lab':[],'performance-lab-many':[],'cold-restore':[],decision:[],'decision-reopen':['decision-b'],work:[],reopen:[],smart:['form'],checkpoint:['scroll','scroll','scroll'],'context-copy':['scroll','scroll'],evidence:['evidence','evidence','evidence']})[phase],'Unexpected actual document loads for '+phase);
      if(phase==='work'||phase==='decision'||phase==='goal'){
        const file=path.join(root,'LiteRustBrowser','browser-data.json');
        assert.equal(fs.realpathSync(file),file);
        assert.ok(fs.statSync(file).size>0&&fs.statSync(file).size<1024*1024);
        const bytes=fs.readFileSync(file);if(phase==='work')snapshot=bytes;else if(phase==='goal')goalSnapshot=bytes;else decisionSnapshot=bytes;assert.ok(bytes.subarray(0,15).equals(Buffer.from('LiteRustDPAPI1\0')));
      }
      const reportLine=log.trimEnd()+'; owned HTTP documents: '+host.hits.length;
      if(many) require('./lab-many-native-receipt.cjs').parseMany(reportLine);
      if(cold)verifyColdReceipt(log);
      console.log(reportLine);
    }finally{
      if(!decision&&!goal)await host.close();
      if(fs.realpathSync(root)!==root||path.dirname(root)!==parent||!path.basename(root).startsWith(prefix))throw new Error('Refusing unexpected cleanup');
      await fs.promises.rm(root,{recursive:true,force:true,maxRetries:15,retryDelay:300});
    }
  }
  }finally{if(decisionHost)await decisionHost.close();if(goalHost)await goalHost.close();}
}
function verifyColdReceipt(log){
  assert.deepEqual(log.trimEnd().split(/\r?\n/),[
    'ok: cold restore owner Ready and Initialize, active then peer actual controllers',
    'ok: exact active native Home document ready without external resources',
    'ok: exact peer native Home document ready without external resources',
    'COLD_RESTORE tabs=24 pinned=2 parked=1 active=24:1 peer=5:2 next=3 live=2 visible=2 home_receipts=2 owner_ready=1 owner_initialize=1',
    'ok: same two live visible pages, 22 cold current tabs and one parked tab',
    'PASS cold-restore'
  ]);
}
module.exports={phasesFor,fixtureServer,verifyColdReceipt};
if(require.main===module)run().catch(e=>{console.error(e);process.exitCode=1});
