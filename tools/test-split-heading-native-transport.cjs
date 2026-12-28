// Chromium CDP transport parity fixture. This exercises real isolated execution
// contexts and object handles, not Tao/WebView2 native event delivery.
'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs');
const {chromium}=require('playwright');
(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  try{
    const context=await browser.newContext({viewport:{width:800,height:500}});
    const pages=[await context.newPage(),await context.newPage()];
    // Playwright fulfills all synthetic navigations locally. No real site,
    // public DNS, remote provider or listening HTTP server participates.
    await context.route('**/*',async route=>{
      const href=new URL(route.request().url());
      if(href.hostname!=='split-fixture.invalid'){await route.abort();return;}
      const i=href.pathname.includes('second')?1:0;
      await route.fulfill({contentType:'text/html',body:'<h2>Heading one</h2><div style="height:'+ (700+i*450) +'px"></div><h2 id="two">Heading two</h2><div style="height:800px"></div>'});
    });
    for(const [i,p] of pages.entries()){
      await p.goto('https://split-fixture.invalid/'+(i?'second':'first'));
      await p.evaluate(()=>{
        window.__marker=true;
        Object.prototype.capture=()=>({labels:['fake unsupported source'],current:0});
      });
    }
    await pages[0].evaluate(()=>document.querySelector('#two').scrollIntoView());
    for(const p of pages) await p.bringToFront();
    const source=fs.readFileSync('ui/navigation-headings.js','utf8');
    async function bind(p,group,id){
      const c=await context.newCDPSession(p);
      const {frameTree:{frame,childFrames}}=await c.send('Page.getFrameTree');
      assert(!childFrames);
      const {executionContextId}=await c.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'LiteRustHeadingSync',grantUniveralAccess:false});
      const hidden=await c.send('Runtime.evaluate',{contextId:executionContextId,expression:'typeof window.__marker',returnByValue:true});
      assert.equal(hidden.result.value,'undefined');
      assert(frame.loaderId);
      const expression='(()=>{if(location.href!=='+JSON.stringify(p.url())+')return null;return ('+source+');})()';
      const r=await c.send('Runtime.evaluate',{contextId:executionContextId,expression,objectGroup:group,silent:true,returnByValue:false,userGesture:false,awaitPromise:false});
      assert(!r.exceptionDetails,JSON.stringify(r.exceptionDetails));
      const objectId=r.result.objectId;assert(objectId);
      const current=async()=>(await c.send('Page.getFrameTree')).frameTree.frame;
      const check=await current();
      assert.equal(check.id,frame.id);assert.equal(check.loaderId,frame.loaderId);
      const snapshot=await c.send('Runtime.callFunctionOn',{objectId,functionDeclaration:'function(id){return this.capture(id);}',arguments:[{value:id}],returnByValue:true,silent:true,userGesture:false});
      assert(!snapshot.exceptionDetails);
      const apply=async index=>(await c.send('Runtime.callFunctionOn',{objectId,functionDeclaration:'function(id,index){return this.scroll(id,index);}',arguments:[{value:id},{value:index}],returnByValue:true,silent:true,userGesture:false})).result.value;
      return {c,objectId,apply,current,frame,snapshot:snapshot.result.value};
    }
    // Native split has two visible child controllers. Headless pages are
    // explicitly foregrounded before each snapshot rather than simulating a
    // native split through a single tab's iframe.
    await pages[0].bringToFront();
    const a=await bind(pages[0],'liteRustHeading-3','3');
    assert.equal(a.snapshot.current,1);
    await pages[1].bringToFront();
    const b=await bind(pages[1],'liteRustHeading-3','3');
    assert.deepEqual(b.snapshot.labels,a.snapshot.labels);
    for(const pane of [a,b]){
      const now=await pane.current();
      assert.equal(now.id,pane.frame.id);assert.equal(now.loaderId,pane.frame.loaderId);
    }
    assert.equal(await b.apply(1),true);
    assert(await pages[1].evaluate(()=>scrollY>1000));
    assert.equal(await b.apply(0),false);
    await b.c.send('Runtime.releaseObjectGroup',{objectGroup:'liteRustHeading-3'});
    await assert.rejects(()=>b.apply(0));
    const c=await bind(pages[1],'liteRustHeading-4','4');
    await pages[1].evaluate(()=>history.pushState(null,'','?new'));
    assert.equal(await c.apply(1),false);
    await pages[1].goto('https://split-fixture.invalid/replacement');
    await assert.rejects(()=>c.apply(0));
    // Same address and main-frame ID, new loader and a dead remote object:
    // a delayed command must not scroll the replacement document.
    const d=await bind(pages[1],'liteRustHeading-5','5');
    const previous=pages[1].url();
    await pages[1].reload();
    const reloaded=await d.current();
    assert.equal(pages[1].url(),previous);
    assert.equal(reloaded.id,d.frame.id);
    assert.notEqual(reloaded.loaderId,d.frame.loaderId);
    await assert.rejects(()=>d.apply(1));
    assert.equal(await pages[1].evaluate(()=>scrollY),0);
    const toolbar=await context.newPage({viewport:{width:390,height:600}});
    const markup=fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'))
      .replace('/* HEADING_CONTROL_SCRIPT */ null',fs.readFileSync('ui/split-heading-control.js','utf8'));
    await toolbar.setContent(markup);
    await toolbar.evaluate(()=>{
      window.sent=[];window.ipc={postMessage:m=>sent.push(JSON.parse(m))};
      window.browserUpdate({tabs:[{id:1,title:'a'},{id:2,title:'b'}],active:0,live_ids:[1,2],url:'https://a.invalid/',window_count:1,split:{panes:[1,2],focus:'first',axis:'horizontal',percent:50,urls:['https://a.invalid','https://b.invalid']},heading_sync:{revision:'17',status:'off'}});
    });
    await toolbar.locator('[data-sync-toggle]').click();
    assert.deepEqual(await toolbar.evaluate(()=>sent.at(-1)),{action:'heading_sync',operation:{kind:'set',revision:'17',enabled:true}});
    console.log('PASS: real Chromium isolated worlds/objectId, retained one-use target, changed URL/same-URL reload/loader and integrated toolbar injection; no WebView2 claim.');
  } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
