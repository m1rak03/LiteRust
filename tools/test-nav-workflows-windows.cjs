'use strict';
// Independent real Windows/WebView2 acceptance phases; each app process starts in
// a different EMPTY local profile root. No OS-wide input or remote debug port.
const assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), os = require('node:os');
const http = require('node:http');
const {once}=require('node:events'), {spawn}=require('node:child_process'), {randomBytes}=require('node:crypto');
const documents={
  form:'<title>Fixture form</title><textarea id="draft" aria-label="Fixture draft"></textarea>',
  scroll:'<title>Fixture scroll</title><main id="long" style="height:9000px">Scroll fixture</main>',
  evidence:'<title>Fixture evidence</title><p>Unselected prefix</p><p><span id="quotation">Bluejayquartz</span></p><p>Unselected suffix</p>'
};
function phasesFor(name='all'){
  const choices={work:['work','reopen'],smart:['smart'],checkpoint:['checkpoint'],evidence:['evidence']};
  if(name==='all')return Object.values(choices).flat();
  if(!Object.hasOwn(choices,name))throw new Error('Expected work, smart, checkpoint, evidence or all');
  return choices[name];
}
async function fixtureServer(nonce,phase){
  if(!/^[a-f0-9]{32}$/.test(nonce))throw new Error('Invalid nonce');
  const route=({smart:'form',checkpoint:'scroll',evidence:'evidence'})[phase],hits=[];
  const s=http.createServer((req,res)=>{
    if(!route||req.method!=='GET'||req.url!=='/'+nonce+'/'+route||req.headers.host!=='127.0.0.1:'+s.address().port){res.writeHead(404).end();return;}
    hits.push(route);
    res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store',
      'Content-Security-Policy':"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"});
    // First document accepts a real selection at the top. The independently
    // reopened document must actually scroll to disclose the same quotation.
    const spacer=route==='evidence'&&hits.length===2?'<div style="height:1600px"></div>':'';
    res.end('<!doctype html><meta charset="utf-8">'+spacer+documents[route]);
  });
  s.listen(0,'127.0.0.1');await once(s,'listening');
  return {port:s.address().port,hits,async close(){const done=new Promise(resolve=>s.close(resolve));s.closeAllConnections();await done;}};
}
async function run(){
  assert.equal(process.platform,'win32','Real Windows/WebView2 required');
  assert.ok(process.argv.length===3||process.argv.length===4);
  const exe=fs.realpathSync(process.argv[2]),parent=fs.realpathSync(os.tmpdir());
  const nonce=randomBytes(16).toString('hex');
  let snapshot=null;
  for(const phase of phasesFor(process.argv[3])){
    const prefix='literust-wf-'+nonce+'-'+phase+'-',root=fs.mkdtempSync(path.join(parent,prefix));
    const host=await fixtureServer(nonce,phase);
    try {
      const env={...process.env};
      for(const key of Object.keys(env))if(/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$/i.test(key))delete env[key];
      Object.assign(env,{LOCALAPPDATA:root,LITERUST_WF_NONCE:nonce,LITERUST_WF_PHASE:phase,LITERUST_WF_PORT:String(host.port)});
      const child=spawn(exe,['--session-self-test','navigation-workflows'],{env,stdio:['pipe','ignore','pipe'],windowsHide:false});
      // Only the first verified, bounded, primary snapshot from THIS run. No user-supplied input path.
      child.stdin.on('error',()=>{});child.stdin.end(phase==='reopen'?snapshot:undefined);
      let stderr='';child.stderr.on('data',v=>{stderr=(stderr+v).slice(-4096);});
      const timer=setTimeout(()=>child.kill(),150000);
      let code;try{[code]=await once(child,'close')}finally{clearTimeout(timer)}
      const report=path.join(root,'workflow.log'),log=fs.existsSync(report)?fs.readFileSync(report,'utf8'):'No native report';
      assert.equal(code,0,phase+' failed; owned HTTP routes: '+JSON.stringify(host.hits)+'\n'+log+'\n'+stderr);
      assert.ok(log.trimEnd().endsWith('PASS '+phase),log);
      assert.deepEqual(host.hits,({work:[],reopen:[],smart:['form'],checkpoint:['scroll','scroll','scroll'],evidence:['evidence','evidence']})[phase],'Unexpected actual document loads for '+phase);
      if(phase==='work'){
        const file=path.join(root,'LiteRustBrowser','browser-data.json');
        assert.equal(fs.realpathSync(file),file);
        assert.ok(fs.statSync(file).size>0&&fs.statSync(file).size<1024*1024);
        snapshot=fs.readFileSync(file);assert.ok(snapshot.subarray(0,15).equals(Buffer.from('LiteRustDPAPI1\0')));
      }
      console.log(log.trimEnd()+'; owned HTTP documents: '+host.hits.length);
    }finally{
      await host.close();
      if(fs.realpathSync(root)!==root||path.dirname(root)!==parent||!path.basename(root).startsWith(prefix))throw new Error('Refusing unexpected cleanup');
      await fs.promises.rm(root,{recursive:true,force:true,maxRetries:15,retryDelay:300});
    }
  }
}
module.exports={phasesFor,fixtureServer};
if(require.main===module)run().catch(e=>{console.error(e);process.exitCode=1});
