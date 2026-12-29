'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),http=require('node:http');
const {spawn}=require('node:child_process'),{once}=require('node:events'),{createHash}=require('node:crypto');
const PASS=[
'ok: explicit BrowserPages with Manual retention',
'ok: ordinary Home starts visible and Normal with an owned DOM marker',
'ok: same Home hidden and Low; pinned Home visible and Normal',
'ok: same Home still Low; pinned Home hidden and Normal; loopback visible and Normal',
'ok: same Home visible and Normal after owner selection; both controls still Normal',
'PASS: target controller, generation, navigation and document marker retained'
];
const required={GITHUB_ACTIONS:'true',RUNNER_ENVIRONMENT:'github-hosted',RUNNER_OS:'Windows',RUNNER_ARCH:'X64',GITHUB_REPOSITORY:'m1rak03/LiteRust',GITHUB_REF:'refs/heads/dot/0.23-performance-preview'};
const hosted=env=>Object.entries(required).every(([k,v])=>env[k]===v);
function validateReceipt(text){assert(Buffer.byteLength(text)<=4096);assert.deepEqual(text.replace(/\r\n/g,'\n').replace(/\n$/,'').split('\n'),PASS);}
// A failed fixture is never a receipt. Emit only a validated prefix count
// and, if present, a single allowlisted categorical stamp failure.
function parseFailureProgress(text){
 assert(Buffer.byteLength(text)<=4096);
 const rows=text===''?[]:text.replace(/\r\n/g,'\n').replace(/\n$/,'').split('\n');
 let detail='';
 if(rows.length&&rows.at(-1).startsWith('FAIL_HINT_STAMP ')){
   const m=/^FAIL_HINT_STAMP stage=([1-5]) role=(target|pinned|loopback) cause=(missing-controller|identity-read|controller-identity|generation|navigation-serial|loading)$/.exec(rows.pop());
   assert(m);const stage=Number(m[1]);
   assert.equal(stage,rows.length);
   assert(stage>=(m[2]==='target'?1:m[2]==='pinned'?3:4));
   detail=' stage='+m[1]+' role='+m[2]+' cause='+m[3];
 }
 assert(rows.length<=PASS.length);assert.deepEqual(rows,PASS.slice(0,rows.length));
 return 'prefix_rows='+rows.length+detail;
}
function logFailureProgress(root){
 try{
   const file=path.join(root,'results.log'),stat=fs.lstatSync(file);assert(stat.isFile()&&stat.size<=4096);
   console.error('Native hint failed progress: '+parseFailureProgress(fs.readFileSync(file,'utf8')));
 }catch{console.error('Native hint failed progress: unavailable or malformed');}
}
function checkRequests(documents,unexpected){assert.equal(documents,1);assert.equal(unexpected,0);}
function parseBuildHashes(text){
  assert(Buffer.byteLength(text)>0&&Buffer.byteLength(text)<=32768);
  const rows=text.replace(/^\ufeff/,'').trim().split(/\r?\n[ \t]*\r?\n+/);assert.equal(rows.length,2);
  return rows.map((s,i)=>{
    const lines=s.split(/\r?\n/).map(x=>x.trim());assert.equal(lines.length,3);
    assert(/^Algorithm[ \t]*:[ \t]*SHA256$/.test(lines[0]));
    const h=/^Hash[ \t]*:[ \t]*([0-9A-Fa-f]{64})$/.exec(lines[1]),p=/^Path[ \t]*:[ \t]*(.+)$/.exec(lines[2]);assert(h&&p);
    assert.equal(path.win32.basename(p[1]),['literust-browser.exe','WebView2Loader.dll'][i]);
    return {hash:h[1].toLowerCase(),path:p[1]};
  });
}
async function verifyBuilt(exe,loader,record){
 assert(fs.statSync(record).size<=32768);const rows=parseBuildHashes(fs.readFileSync(record,'utf8'));
 for(const [i,f] of [exe,loader].entries()){
   const resolved=fs.realpathSync(f);assert.equal(fs.realpathSync(rows[i].path),resolved);
   const hash=createHash('sha256');for await(const chunk of fs.createReadStream(resolved))hash.update(chunk);assert.equal(hash.digest('hex'),rows[i].hash);
 }
}
function fixtureEnv(parent,root,port){
 const env={...parent};
 for(const key of Object.keys(env))if(/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$|^(https?|all|no|ftp)_proxy$/i.test(key))delete env[key];
 return Object.assign(env,{LOCALAPPDATA:root,LITERUST_SESSION_TEST_ROOT:root,LITERUST_HINT_PORT:String(port),LITERUST_HINT_GATE:'1'});
}
async function run(exeArg){
 assert.equal(process.platform,'win32');assert(hosted(process.env));assert.equal(process.env.LITERUST_HINT_GATE,'1');
 const exe=fs.realpathSync(exeArg),temp=fs.realpathSync(process.env.RUNNER_TEMP),root=fs.mkdtempSync(path.join(temp,'literust-hint-'));
 let documents=0,unexpected=0;
 const server=http.createServer((req,res)=>{
  if(req.method==='GET'&&req.url==='/owned-hint-control'){
   documents++;res.writeHead(200,{'Content-Type':'text/html','Cache-Control':'no-store','Content-Security-Policy':"default-src 'none'; img-src data:"});res.end('<!doctype html><link rel="icon" href="data:,"><title>Hint control</title><p>Owned loopback fixture</p>');
  }else{unexpected++;res.writeHead(404).end();}
 });
 try{
  server.listen(0,'127.0.0.1');await once(server,'listening');
  const env=fixtureEnv(process.env,root,server.address().port);
  const child=spawn(exe,['--session-self-test','hint-transition'],{env,stdio:['ignore','ignore','pipe'],windowsHide:true});
  let stderr='';child.stderr.on('data',d=>{stderr=(stderr+d.toString()).slice(-1024)});
  const timer=setTimeout(()=>child.kill(),55000);
  try{const [code]=await once(child,'close');if(code!==0)logFailureProgress(root);assert.equal(code,0,'Native transition failed: '+stderr);}
  finally{clearTimeout(timer);if(child.exitCode===null&&!child.killed)child.kill();}
  const report=path.join(root,'results.log'),stat=fs.lstatSync(report);assert(stat.isFile()&&stat.size>0&&stat.size<=4096);
  const text=fs.readFileSync(report,'utf8');validateReceipt(text);checkRequests(documents,unexpected);console.log(text.trimEnd());console.log('PASS: exactly one owned HTTP control document; no other owned requests');
 }finally{
  const closed=new Promise(r=>server.close(r));server.closeAllConnections();await closed;const real=fs.realpathSync(root);
  assert.equal(path.dirname(real),temp);assert(path.basename(real).startsWith('literust-hint-'));await fs.promises.rm(real,{recursive:true,force:true,maxRetries:6,retryDelay:300});
 }
}
module.exports={PASS,hosted,validateReceipt,checkRequests,parseBuildHashes,fixtureEnv,parseFailureProgress};
if(require.main===module)(process.argv[2]==='--verify-built'?verifyBuilt(...process.argv.slice(3)):run(process.argv[2])).catch(e=>{console.error(String(e.message).slice(0,1536));process.exitCode=1;});
