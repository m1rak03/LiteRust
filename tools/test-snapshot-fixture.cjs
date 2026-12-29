// Real Chromium, exact synthetic ghost-snapshot representation and transport.
// Does not claim Windows WebView2 or durable-save acceptance.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const {chromium}=require('playwright');
const {fixtureServer, variants, texts}=require('./snapshot-fixture.cjs');
(async()=>{
 const nonce='cd'.repeat(16);
 assert.throws(()=>fixtureServer('bad'));
 const rejected=await fixtureServer(nonce);
 try {
  assert.equal((await fetch(rejected.url,{method:'POST'})).status,404);
  assert.equal((await fetch(rejected.url+'/foreign')).status,404);
  assert.deepEqual(rejected.hits,[]);
  assert.equal(rejected.rejected.length,2);
 }finally{await rejected.close();}
 const host=await fixtureServer(nonce);
 const browser=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try {
  const p=await browser.newPage({viewport:{width:700,height:500}});
  const cdp=await p.context().newCDPSession(p), script=fs.readFileSync('ui/page-evidence.js','utf8');
  const external=[];
  p.on('request',r=>{if(r.url()!==host.url&&!r.url().startsWith('data:'))external.push(r.url());});
  for(const [i,name] of variants.entries()){
   await p.goto(host.url);
   const {frameTree:{frame}}=await cdp.send('Page.getFrameTree');
   const {executionContextId}=await cdp.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'synthetic-snapshot-preflight'});
   const read=async()=> (await cdp.send('Runtime.evaluate',{contextId:executionContextId,expression:'('+script+')('+JSON.stringify({action:'snapshot',url:host.url})+')',returnByValue:true})).result.value;
   assert.deepEqual(await read(),{status:'ok',url:host.url,text:texts[name]},name);
   assert.deepEqual(await read(),{status:'ok',url:host.url,text:texts[name]},'repeat is read-only');
   assert.equal(await p.evaluate(()=>scrollY),0);
   assert.deepEqual(host.hits,variants.slice(0,i+1),'exact same URL loads only');
  }
  assert.deepEqual(host.rejected,[]);
  assert.deepEqual(external,[]);
  const extra=await fetch(host.url);assert.equal(extra.status,409);
  assert.deepEqual(host.hits,[...variants,'excess']);
  console.log('PASS synthetic visible snapshot, unchanged/changed/empty literal, repeat read, hidden/form exclusions, no unrelated routes/network');
 }finally{await browser.close();await host.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
