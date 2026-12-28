'use strict';
// Real Chromium isolated-world protocol preflight, NOT WebView2 / COM / HWND.
// The shadow-root case documents a real coverage limitation; do not silently
// reinterpret its outcome as proof that the runtime may be enabled.
const assert=require('node:assert/strict'),fs=require('node:fs'),http=require('node:http');
const {once}=require('node:events'),{chromium}=require('playwright');
const script=fs.readFileSync('ui/pencil-viewport-observer.js','utf8');
const body='<!doctype html><meta charset="utf-8"><link rel="icon" href="data:,"><style>body{margin:0;height:2200px} #nested{width:200px;height:85px;overflow:auto}</style><div id="nested"><div style="height:400px">Synthetic fixture</div></div><div id="shadow"></div><div id="later-shadow"></div>';
(async()=>{
 const route='/owned-viewport',hits=[],server=http.createServer((req,res)=>{
  if(req.method!=='GET'||req.url!==route||req.headers.host!=='127.0.0.1:'+server.address().port){hits.push('foreign');res.writeHead(404).end();return;}
  hits.push('owned');res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store'}).end(body);
 });
 server.listen(0,'127.0.0.1');await once(server,'listening');
 const source='http://127.0.0.1:'+server.address().port+route;
 let browser,shadowGap=false;
 try{
 browser=await chromium.launch({executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE,headless:true});
 const p=await browser.newPage({viewport:{width:600,height:400},deviceScaleFactor:1}),network=[],errors=[];
 p.on('request',r=>network.push(r.url()));p.on('pageerror',e=>errors.push(e.message));
 await p.goto(source);await p.evaluate(()=>{
   const closed=document.getElementById('shadow').attachShadow({mode:'closed'});
   const scroller=document.createElement('div');scroller.style.cssText='height:80px;width:140px;overflow:auto';
   const inner=document.createElement('div');inner.style.height='400px';scroller.append(inner);closed.append(scroller);
   window.fixtureScroller=scroller; // TEST FIXTURE ONLY; not accessed by isolated observer.
 });
 const c=await p.context().newCDPSession(p),events=[];
 c.on('Runtime.bindingCalled',e=>events.push(e));
 let idx=0;
 const arm=async()=>{
   const {frameTree}=await c.send('Page.getFrameTree');assert.equal(frameTree.frame.url,source);
   assert(!frameTree.childFrames);
   const name='literustPencilFixture'+(++idx);
   const {executionContextId}=await c.send('Page.createIsolatedWorld',{frameId:frameTree.frame.id,worldName:name,grantUniveralAccess:false});
   await c.send('Runtime.addBinding',{name,executionContextId});
   // Do not expose the observer or call into the main world.
   const result=await c.send('Runtime.evaluate',{contextId:executionContextId,expression:script+'('+JSON.stringify(name)+','+JSON.stringify(source)+')',
    objectGroup:name,returnByValue:false,silent:true,userGesture:false});
   assert(!result.exceptionDetails,JSON.stringify(result.exceptionDetails));assert(result.result.objectId);
   const id=result.result.objectId;
   const sample=async()=>{
     const v=await c.send('Runtime.callFunctionOn',{objectId:id,functionDeclaration:'function(){return this.sample()}',returnByValue:true,awaitPromise:true,silent:true,userGesture:false});
     assert(!v.exceptionDetails);return v.result.value;
   };
   const dispose=async()=>{
     const v=await c.send('Runtime.evaluate',{contextId:executionContextId,expression:'(()=>{const k=Symbol.for('+JSON.stringify(name)+');const o=globalThis[k];return !o||o.dispose()===true;})()',returnByValue:true,silent:true,userGesture:false});
     assert.equal(v.result.value,true);
     await c.send('Runtime.removeBinding',{name});await c.send('Runtime.releaseObjectGroup',{objectGroup:name});
   };
   assert.equal(await p.evaluate(name=>typeof globalThis[name],name),'undefined');
   assert.equal(await p.evaluate(name=>typeof globalThis[Symbol.for(name)],name),'undefined');
   const initial=await sample();assert.equal(initial.epoch,0);assert.equal(initial.document,true);assert.equal(initial.visible,true);
   const m=await c.send('Page.getLayoutMetrics'),l=m.cssLayoutViewport,v=m.cssVisualViewport;
   assert.deepEqual(initial.scroll,[l.pageX,l.pageY]);assert.deepEqual(initial.client,[l.clientWidth,l.clientHeight]);
   assert.deepEqual(initial.visual,[v.pageX,v.pageY,v.clientWidth,v.clientHeight,v.offsetX,v.offsetY,v.scale]);
   assert.deepEqual(initial.inner,[600,400]);assert.equal(initial.ratio,1);
   return {sample,dispose,name,executionContextId};
 };
 const assertRevoked=async (a,op)=>{
   const s=await a.sample();assert(s.epoch>0,op+' did not advance');
   const own=events.filter(e=>e.name===a.name);assert.equal(own.length,1);
   assert.deepEqual(own[0],{name:a.name,payload:'1',executionContextId:a.executionContextId});
   return s;
 };
 // The stored page model is text/viewport-relative, not a semantic anchor.
 // If a visible synthetic point moves while the exact sampled tuple stays
 // unchanged and there is no revocation event, native positive tests may NOT
 // justify enabling the live product gate.
 const shadowWitness=async (a,which,offset)=>{
   const before=await a.sample();
   const moved=await p.evaluate(([key,n])=>{
     const el=window[key],child=el.firstElementChild;
     const old=child.getBoundingClientRect().top;
     el.scrollTop=n;
     return {old,now:child.getBoundingClientRect().top,scroll:el.scrollTop};
   },[which,offset]);
   assert.equal(moved.scroll,offset);assert.equal(moved.old-moved.now,offset);
   const after=await a.sample();
   const gap=after.epoch===0&&events.filter(e=>e.name===a.name).length===0;
   if(gap){
     assert.deepEqual(after,before,'Exact viewport proof remains unchanged while closed-shadow content moves');
     const gate=fs.readFileSync('src/pencil_host.rs','utf8');
     assert.match(gate,/pub const PRODUCT_ADMISSION_READY:\s*bool\s*=\s*false\s*;/,
       'Observed live viewport authority gap: release admission must stay closed');
   }
   return gap;
 };
 const markup=await p.evaluate(()=>document.documentElement.outerHTML);
 let a=await arm();
 await p.evaluate(()=>{window.scrollTo(0,120);window.scrollTo(0,0);}); // equal final position, one task
 let s=await assertRevoked(a,'top-level ABA');assert.deepEqual(s.scroll,[0,0]);
 await a.dispose();
 a=await arm();await p.evaluate(()=>{const el=document.getElementById('nested');el.scrollTop=80;el.scrollTop=0;});
 s=await assertRevoked(a,'nested light DOM ABA');assert.deepEqual(s.scroll,[0,0]);
 await a.dispose();
 a=await arm();await p.setViewportSize({width:620,height:400});await p.setViewportSize({width:600,height:400});
 await assertRevoked(a,'resize ABA');await a.dispose();
 a=await arm();
 // Exact controlled disclosure of a non-composed closed-shadow scroll. The
 // isolated document listener does not gain access to the closed subtree.
 shadowGap=await shadowWitness(a,'fixtureScroller',45);
 if(shadowGap)console.log('OBSERVED LIMITATION: existing closed-shadow content moved; exact proof unchanged; runtime remains disabled');
 else console.log('Closed shadow-root fixture did revoke in this Chromium build; native general-case proof still required');
 await a.dispose();
 // A one-time pre-admission subtree census would not cover a root created
 // after admission. Same normal local fixture; no page observer modification.
 a=await arm();
 await p.evaluate(()=>{
   const closed=document.getElementById('later-shadow').attachShadow({mode:'closed'});
   const scroller=document.createElement('div');scroller.style.cssText='height:80px;width:140px;overflow:auto';
   const inner=document.createElement('div');inner.style.height='400px';scroller.append(inner);closed.append(scroller);
   window.fixtureLaterScroller=scroller;
 });
 const laterGap=await shadowWitness(a,'fixtureLaterScroller',35);
 if(laterGap)console.log('OBSERVED LIMITATION: post-admission closed-shadow content moved; exact proof unchanged; runtime remains disabled');
 else console.log('Post-admission closed shadow fixture revoked; native general-case proof still required');
 await a.dispose();
 const before=events.length;
 await p.evaluate(()=>{window.scrollTo(0,160);document.getElementById('nested').scrollTop=50;window.fixtureScroller.scrollTop=60;window.fixtureLaterScroller.scrollTop=60;});
 await p.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
 assert.equal(events.length,before,'removed own listeners must not send late notices');
 assert.equal(await p.evaluate(()=>document.documentElement.outerHTML),markup);
 assert.deepEqual(network,[source]);assert.deepEqual(hits,['owned']);assert.deepEqual(errors,[]);
 console.log('PASS trusted scoped isolated observer, top and light DOM nested ABA, resize, real metrics, exact receiver, disposal, unchanged markup and no extra HTTP');
 }finally{
  if(browser)await browser.close();
  const done=new Promise(r=>server.close(r));server.closeAllConnections();await done;
 }
})().catch(e=>{console.error(e);process.exitCode=1});
