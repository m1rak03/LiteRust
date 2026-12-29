'use strict';
// Actual Chromium preflight of the native fixture's fail-closed hostname route.
// No intercepted/mock pages, no network requests outside the owned loopback listener.
const assert=require('node:assert/strict'),http=require('node:http'),fs=require('node:fs'),{chromium}=require('playwright');
const evidence=fs.readFileSync('ui/page-evidence.js','utf8');
const {fixtureServer,phasesFor}=require('./test-nav-workflows-windows.cjs');
(async()=>{
 const phases=phasesFor('live');
 assert.deepEqual(phases,['live-present','live-missing','live-unknown']);
 for(const phase of phases){
  const nonce='ac'.repeat(16),domain='revisit-'+nonce+'.fixture.invalid',url='http://'+domain+'/live-story';
  let consent=false;
  const h=await fixtureServer(nonce,phase,()=>false,()=>consent);
  const env=Object.fromEntries(Object.entries(process.env).filter(([k])=>! /^(https?|all|no|ftp)_proxy$/i.test(k)));
  let browser;
  try{
   browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined,env,
    args:['--no-proxy-server','--disable-background-networking','--host-resolver-rules=MAP '+domain+' 127.0.0.1:'+h.port+', MAP * ~NOTFOUND']});
   const p=await browser.newPage({viewport:{width:1120,height:620}});
   await p.goto(url);assert.equal(p.url(),url);assert.equal(await p.locator('#quotation').textContent(),'Bluejayquartz');
   // Passive reload retains the original document and does not authorize revision 2.
   consent='reload';await p.reload();
   assert.equal(await p.locator('#quotation').textContent(),'Bluejayquartz');
   consent='navigate';await p.goto(url);
   assert.equal(p.url(),url);
   assert.equal(await p.locator('#quotation').textContent(),phase==='live-missing'?'Amberquartz':'Bluejayquartz');
   const result=await p.locator('#quotation').evaluate(el=>el.getBoundingClientRect().top<innerHeight);
   assert.equal(result,phase!=='live-unknown');
   const session=await p.context().newCDPSession(p);
   const {frameTree:{frame}}=await session.send('Page.getFrameTree');
   const {executionContextId}=await session.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'LiteRustLiveRevisitFixture'});
   const {result:{objectId}}=await session.send('Runtime.evaluate',{expression:'document',contextId:executionContextId,returnByValue:false});
   const checked=await session.send('Runtime.callFunctionOn',{objectId,functionDeclaration:'function(r){if(this!==document)return {status:"unknown"};return ('+evidence+')(r)}',arguments:[{value:{action:'revisit',url,literals:['Bluejayquartz']}}],returnByValue:true,silent:true,userGesture:false});
   assert.deepEqual(checked.result.value,{status:'checked',marks:[phase==='live-unknown'?null:phase==='live-present']});
   assert.deepEqual(h.hits,['initial','reload','navigate']);
   await assert.rejects(p.goto('http://unmapped.fixture.invalid/live-story'),/ERR_NAME_NOT_RESOLVED/);
   assert.deepEqual(h.hits,['initial','reload','navigate']);
   // A fourth GET must never be served even with persistent consent.
   const status=await new Promise((resolve,reject)=>{const r=http.get({hostname:'127.0.0.1',port:h.port,path:'/live-story',headers:{host:domain}},res=>{res.resume();resolve(res.statusCode)});r.on('error',reject)});
   assert.equal(status,409);assert.deepEqual(h.hits,['initial','reload','navigate','blocked']);
   console.log('PASS actual mapped origin, three authorized loopback documents, isolated tri-state, refused extra GET and unmapped hostname:',phase);
  }finally{await browser?.close();await h.close()}
 }
})().catch(e=>{console.error(e);process.exitCode=1});
