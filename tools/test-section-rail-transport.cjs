// Synthetic Chromium transport, NOT the Tao/COM event loop. Uses the product's
// isolated objects with no trusted-event forging or data read from real sites.
'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs'),{chromium}=require('playwright');
(async()=>{const br=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE});try{
 const ctx=await br.newContext({viewport:{width:780,height:500}}),source=fs.readFileSync('ui/navigation-headings.js','utf8');
 const pages=[await ctx.newPage(),await ctx.newPage()]; let external=0;
 await ctx.route('**/*',r=>{const u=new URL(r.request().url());if(u.origin!=='https://rail.invalid'){external++;return r.abort()}
   return r.fulfill({contentType:'text/html',body:'<!doctype html><style>body,h2{margin:0}section{height:'+(u.pathname==='/left'?700:970)+'px}</style>'+['One','Two','Three'].map(x=>'<h2>'+x+'</h2><section></section>').join('')})});
 for(const [i,p] of pages.entries())await p.goto('https://rail.invalid/'+(i?'right':'left'));
 const clients=await Promise.all(pages.map(p=>ctx.newCDPSession(p))),stamp=async c=>(await c.send('Page.getFrameTree')).frameTree.frame;let seq=0;
 async function bind(i){const c=clients[i],id=String(++seq),frame=await stamp(c),group='rail-fixture-'+id;
   const {executionContextId}=await c.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'LiteRustHeadingSync',grantUniveralAccess:false});
   const {result:{objectId}}=await c.send('Runtime.evaluate',{contextId:executionContextId,expression:source,objectGroup:group,silent:true,userGesture:false});assert(objectId);
   const call=async(method,...args)=>{const r=await c.send('Runtime.callFunctionOn',{objectId,functionDeclaration:'function(id,index){return this.'+method+'(id,index);}',arguments:[id,...args].map(value=>({value})),returnByValue:true,silent:true,userGesture:false});assert(!r.exceptionDetails);return r.result.value};
   const same=async()=>{const n=await stamp(c);return n.url===frame.url&&n.id===frame.id&&n.loaderId===frame.loaderId};
   assert(await same());const outline=await call('capture');assert(outline);
   return {outline,call,same,release:()=>c.send('Runtime.releaseObjectGroup',{objectGroup:group})};
 }
 async function both(idx){const [a,b]=await Promise.all([bind(0),bind(1)]);try{
   assert.equal(a.outline.current,b.outline.current);assert.equal(a.outline.labels[idx],b.outline.labels[idx]);assert(await a.same()&&await b.same());
   assert.equal(await a.call('advance',idx),'confirmed');assert(await a.call('sectionAt',idx));assert(!await a.call('sectionAt',idx));assert(await a.same()&&await b.same());
   assert.equal(await b.call('advance',idx),'confirmed');assert.equal(await b.call('advance',idx),'refused');
   const ys=await Promise.all(pages.map(p=>p.evaluate(()=>scrollY)));if(idx)assert(ys[1]>ys[0]&&ys[0]>=700);else assert.deepEqual(ys,[0,0]);
 }finally{await Promise.all([a.release(),b.release()])}}
 await both(1);await both(0);
 let a=await bind(0);await pages[0].mouse.move(200,160);await pages[0].mouse.wheel(0,1000);await pages[0].waitForFunction(()=>scrollY>800);
 assert.equal(await a.call('advance',1),'refused');assert.equal(await pages[1].evaluate(()=>scrollY),0);await a.release();
 await pages[0].evaluate(()=>scrollTo(0,0));a=await bind(0);await pages[0].evaluate(()=>document.querySelectorAll('h2')[1].textContent='Changed');assert.equal(await a.call('advance',1),'refused');await a.release();
 await pages[0].reload();let [l,r]=await Promise.all([bind(0),bind(1)]);
 assert.equal(await l.call('advance',1),'confirmed');await pages[1].reload();assert.equal(await r.same(),false);await assert.rejects(()=>r.call('advance',1));
 assert.equal(await pages[1].evaluate(()=>scrollY),0);await Promise.all([l.release(),r.release()]);
 // Clamping near the bottom is not a confirmation for the wrong reading line.
 await pages[1].evaluate(()=>{document.querySelector('section:last-of-type').style.height='1px'});r=await bind(1);
 assert.equal(await r.call('advance',2),'unconfirmed');assert(!await r.call('sectionAt',2));await r.release();
 assert.equal(external,0);console.log('PASS: real isolated Chromium retained objects: forward/backward unequal layouts, one-shot, page wheel/DOM change cancels, same-URL reload invalidates destination after first confirmation, clamped movement not overstated.');
}finally{await br.close()}})().catch(e=>{console.error(e);process.exitCode=1});
