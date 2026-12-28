// Chromium CDP protocol analogue of the native WebView2 bridge. This is not
// execution of the LiteRust Windows binary.
const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
const source=fs.readFileSync('ui/page-evidence.js','utf8');
(async()=>{
 const browser=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  const context=await browser.newContext({viewport:{width:700,height:420}}),p=await context.newPage();
  const url='https://isolated.example.invalid/test';
  await p.route('**/*',route=>route.request().url()===url?route.fulfill({contentType:'text/html; charset=utf-8',body:'<div id="allowed">Книга 🧾</div><textarea>PRIVATE_SENTINEL</textarea><div hidden>HIDDEN_SENTINEL</div><div style="height:1600px"></div><div id="quote">Exact quote</div>'}):route.abort());
  const cdp=await context.newCDPSession(p);
  await p.goto(url);
  // Hostile page prototypes must not control the isolated JS intrinsic calls.
  await p.evaluate(()=>{
    CharacterData.prototype.substringData=function(){return 'FORGED_MAIN_WORLD'};
    window.__liteRustEvidenceLocate='forged';
  });
  const createWorld=async()=>{
    const {frameTree:{frame}}=await cdp.send('Page.getFrameTree');
    assert.equal(frame.url,url);
    return (await cdp.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'LiteRustPageEvidence'})).executionContextId;
  };
  let world=await createWorld();
  const evaluate=async(expression,id=world)=>{
    const r=await cdp.send('Runtime.evaluate',{expression,contextId:id,returnByValue:true,silent:true,awaitPromise:false});
    assert.equal('exceptionDetails' in r,false);return r.result.value;
  };
  const action=(extra)=>JSON.stringify({url,...extra});
  const read=(token)=>evaluate(`(()=>{if(document.visibilityState!=='visible')return {status:'ineligible'};delete globalThis.__liteRustEvidenceLocate;const value=(${source})(${action({action:'snapshot'})});if(value.status==='ok')globalThis.__liteRustEvidenceLocate=${JSON.stringify(token)};return value;})()`);
  const locate=(token,args)=>evaluate(`(()=>{if(document.visibilityState!=='visible'||globalThis.__liteRustEvidenceLocate!==${JSON.stringify(token)})return {status:'stale'};delete globalThis.__liteRustEvidenceLocate;return (${source})(${action({action:'locate',...args})});})()`);
  const first=await read('1');assert.equal(first.status,'ok');assert.match(first.text,/Книга 🧾/u);assert.doesNotMatch(first.text,/SENTINEL|FORGED_MAIN_WORLD/);
  assert.equal(await p.evaluate(()=>window.__liteRustEvidenceLocate),'forged');
  console.log('PASS isolated CDP world ignores forged main-world text prototype and marker');
  const literal='Exact quote',start=first.text.indexOf(literal),args={expected:first.text,literal,start,end:start+literal.length};
  assert.equal((await locate('1',args)).status,'ok');assert((await p.evaluate(()=>scrollY))>300);
  await p.evaluate(()=>scrollTo(0,0));
  assert.equal((await locate('1',args)).status,'stale');assert.equal(await p.evaluate(()=>scrollY),0);
  console.log('PASS one-use same-context locate marker');
  const newRead=await read('2');assert.equal(newRead.text,first.text);
  await p.evaluate(()=>document.getElementById('allowed').textContent='Changed');
  assert.equal((await locate('2',args)).status,'stale');assert.equal(await p.evaluate(()=>scrollY),0);
  console.log('PASS changed text refuses later scroll');
  await read('3');
  const oldWorld=world;await p.reload();world=await createWorld();
  assert.equal((await locate('3',args)).status,'stale');assert.equal(await p.evaluate(()=>scrollY),0);
  let oldRejected=false;try{
    // Chromium normally destroys the old numeric context; even if a
    // runtime reused the numeric ID, an absent one-use marker is required.
    oldRejected=(await evaluate("({status: globalThis.__liteRustEvidenceLocate==='3'?'bad':'stale'})",oldWorld)).status==='stale';
  }catch{oldRejected=true}
  assert(oldRejected);
  console.log('PASS same-URL reload does not inherit old isolated locate authority');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exit(1)});
