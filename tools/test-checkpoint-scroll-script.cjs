'use strict';
const {execFileSync}=require('node:child_process'),assert=require('node:assert/strict'),{chromium}=require('playwright');
(async()=>{
 // Generate with the production Rust Target::script(), not a checked-in JS copy.
 const script=execFileSync(process.env.CARGO || 'cargo', ['run','--quiet','--locked','--no-default-features','--example','checkpoint_scroll_fixture'], {encoding:'utf8'});
 const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE || process.env.LITERUST_CHROMIUM || undefined});
 try{
   const p=await browser.newPage({viewport:{width:600,height:400}}),requests=[];
   await p.route('**/*',route=>route.request().url()!=='https://scroll.test/document'?route.abort():route.fulfill({contentType:'text/html',body:"<!doctype html><meta charset=utf-8><body style='width:3000px;height:5000px'><input id=secret value=PRIVATE><iframe srcdoc='<p>child</p>'></iframe></body>"}));
   p.on('request',r=>requests.push(r.url()));
   await p.goto('https://scroll.test/document');
   await p.evaluate(()=>{window.scrollTo(37,1234);document.querySelector('#secret').value='FORM-DRAFT';localStorage.private='SECRET'});
   const before=requests.slice();
   assert.deepEqual(await p.evaluate(script),[37,1234]);
   assert.deepEqual(requests,before);
   assert.equal(await p.evaluate(()=>document.querySelector('#secret').value),'FORM-DRAFT');
   console.log('PASS exact owned top-level address returns only scroll integers, no form or network changes');
   const child=p.frames().find(f=>f!==p.mainFrame());
   assert.equal(await child.evaluate(script),null);
   await p.evaluate(()=>{location.hash='secret'});
   assert.equal(await p.evaluate(script),null);
   await p.evaluate(()=>history.replaceState({},'','/elsewhere'));
   assert.equal(await p.evaluate(script),null);
   assert.deepEqual(requests,before);
   console.log('PASS framed, hash-changed and same-document replaced source return unknown, no new requests');
   await p.evaluate(()=>history.replaceState({},'','/document'));
   await p.evaluate(()=>Object.defineProperty(window,'scrollY',{get:()=>Infinity,configurable:true}));
   assert.equal(await p.evaluate(script),null);
   console.log('PASS non-finite coordinate cannot become valid scroll data');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
