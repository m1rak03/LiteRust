// Real Chromium isolated-world transport; local routes only, not a WebView2 run.
'use strict';
const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
(async()=>{
 const b=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});
 try{
  const p=await b.newPage(),c=await p.context().newCDPSession(p),url='https://news.example.invalid/story';
  let requests=0;
  await p.route('**/*',r=>{requests++;return r.fulfill({contentType:'text/html; charset=utf-8',body:'<p>Цена 40 €</p><form>PRIVATE_FORM</form><p hidden>PRIVATE_HIDDEN</p><p contenteditable>PRIVATE_EDIT</p>'})});
  await p.goto(url);
  await p.evaluate(()=>{String.prototype.includes=()=>true;CharacterData.prototype.substringData=()=>'FORGED'});
  const {frameTree:{frame}}=await c.send('Page.getFrameTree');
  const {executionContextId}=await c.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'LiteRustLiveRevisit'});
  const {result:{objectId}}=await c.send('Runtime.evaluate',{expression:'document',contextId:executionContextId,returnByValue:false,objectGroup:'revisit'});
  const source=fs.readFileSync('ui/page-evidence.js','utf8');
  const call=(literals,sourceUrl=url)=>c.send('Runtime.callFunctionOn',{objectId,functionDeclaration:'function(r){if(this!==document||document.visibilityState!=="visible")return {status:"unknown"};return ('+source+')(r)}',arguments:[{value:{action:'revisit',url:sourceUrl,literals}}],returnByValue:true,silent:true,userGesture:false});
  const read=async(...xs)=>(await call(...xs)).result.value;
  assert.deepEqual(await read(['Цена 40 €','PRIVATE_FORM','PRIVATE_HIDDEN','PRIVATE_EDIT']),{status:'checked',marks:[true,false,false,false]});
  assert.deepEqual(await read(['FORGED']),{status:'checked',marks:[false]});
  const before=await p.evaluate(()=>scrollY);await p.evaluate(()=>document.querySelector('p').textContent='Цена 41 €');
  assert.deepEqual(await read(['Цена 40 €']),{status:'checked',marks:[false]});
  assert.equal(await p.evaluate(()=>scrollY),before);assert.equal(requests,1);
  assert.notEqual((await read([''],url+'?secret=1')).status,'checked');
  await p.evaluate(()=>{const e=document.createElement('p');e.id='beyond';e.style.marginTop='200vh';e.textContent='OUTSIDE_VISIBLE_VIEWPORT';document.body.append(e)});
  assert.deepEqual(await read(['OUTSIDE_VISIBLE_VIEWPORT','Цена 41 €']),{status:'checked',marks:[null,true]});
  await p.evaluate(()=>{document.querySelector('#beyond').remove();const cover=document.createElement('div');cover.id='cover';cover.style.cssText='position:fixed;inset:0;pointer-events:none;background:black';document.body.append(cover)});
  assert.notEqual((await read(['Цена 41 €'])).status,'checked');
  await p.evaluate(()=>document.querySelector('#cover').remove());
  await p.evaluate(()=>document.querySelector('p').style.transform='translateX(1px)');
  assert.notEqual((await read(['Цена 40 €'])).status,'checked');
  await p.reload(); const frame2=(await c.send('Page.getFrameTree')).frameTree.frame;
  assert.notEqual(frame.loaderId,frame2.loaderId);await assert.rejects(call(['Цена 40 €']));
  console.log('PASS real Chromium isolated retained document: enum-only, no hidden/form/editable data, no page JS spoof, no scroll/network, unknown on incomplete, same-URL reload invalidates handle');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
