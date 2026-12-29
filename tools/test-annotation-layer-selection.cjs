// Synthetic Chromium CDP analogue only; never a native Windows/overlay rendering test.
const {chromium}=require('playwright'),fs=require('node:fs'),assert=require('node:assert/strict');
const read=fs.readFileSync('ui/page-evidence.js','utf8');
const pre=fs.readFileSync('examples/annotation_layer/visible-selection.js','utf8');
const url='https://annotation.example.invalid/article';
(async()=>{
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try {
  const p=await b.newPage({viewport:{width:640,height:360}}),network=[];
  await p.route('**/*',r=>{network.push(r.request().url());return r.request().url()===url?r.fulfill({contentType:'text/html; charset=utf-8',body:`<!doctype html><meta charset=utf-8><style>body{font:24px sans-serif}</style><span id=q>Книга &amp; &lt;b&gt;</span><label><input id=p type=password value=not_read></label><form><p id=f>FORM_FIELD</p></form><div hidden id=h>NOT_VISIBLE</div><div contenteditable=true id=e>EDITABLE_FIELD</div><div style="height:800px"></div><span id=far>Not in viewport</span>`}):r.abort()});
  await p.goto(url);const s=await p.context().newCDPSession(p);
  const world=async()=>{const {frameTree:{frame}}=await s.send('Page.getFrameTree');assert.equal(frame.url,url);
   const {executionContextId:id}=await s.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'LiteRustAnnotationFixture'});return {id,loader:frame.loaderId}};
  let w=await world();
  const call=async(target=url)=>{const res=await s.send('Runtime.evaluate',{expression:`(${pre})(${JSON.stringify(target)},(${read}))`,contextId:w.id,returnByValue:true,silent:true});assert(!res.exceptionDetails);return res.result.value};
  const choose=(id)=>p.locator('#'+id).evaluate(e=>{let r=new Range();r.setStart(e.firstChild,0);r.setEnd(e.firstChild,e.firstChild.length);let s=getSelection();s.removeAllRanges();s.addRange(r)});
  await p.evaluate(()=>{CharacterData.prototype.substringData=()=> 'FORGED';window.marker=0;new MutationObserver(x=>window.marker+=x.length).observe(document,{childList:true,attributes:true,characterData:true,subtree:true})});
  await choose('q');const before=network.length;
  const baseline=await p.evaluate(()=>[document.activeElement.tagName,scrollY,document.body.innerHTML,window.marker]);
  assert.deepEqual(await call(),{status:'ok',url,text:'Книга & <b>'});assert.deepEqual(await call(url+'#else'),{status:'stale'});
  assert.deepEqual(await p.evaluate(()=>[document.activeElement.tagName,scrollY,document.body.innerHTML,window.marker]),baseline);
  assert.equal(network.length,before);console.log('PASS isolated visible literal; no DOM/focus/scroll/network effect or main-world forgery');
  for(const id of ['f','h','e','far']){await choose(id);let r=await call();assert.notEqual(r.status,'ok',id);assert.deepEqual(Object.keys(r),['status'])}
  await choose('q');await p.locator('#p').focus();assert.notEqual((await call()).status,'ok');console.log('PASS offscreen, hidden, form, editable and password focus rejected without returning text');
  await p.locator('#p').blur();await choose('q');
  await p.evaluate(()=>{const x=document.createElement('div');x.id='cover';x.style='position:fixed;inset:0;z-index:100;background:white';document.body.append(x)});
  assert.deepEqual(await call(),{status:'incomplete'});
  await p.locator('#cover').evaluate(x=>x.style.pointerEvents='none');
  assert.deepEqual(await call(),{status:'incomplete'},'paint-only cover should not reveal selected text');
  await p.locator('#cover').evaluate(x=>x.remove());
  await p.evaluate(()=>{const frag=document.createDocumentFragment();for(let i=0;i<610;i++)frag.append(document.createElement('span'));document.body.append(frag)});
  assert.deepEqual(await call(),{status:'incomplete'},'structure budget fails closed');
  const older=w;await p.reload();w=await world();assert.notEqual(w.loader,older.loader);assert.notEqual((await call()).status,'ok');
  console.log('PASS pointer-intercepting and paint-only covers plus oversized layout rejected; same-URL reload has fresh loader/no selection');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
