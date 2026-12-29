const { chromium }=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const src=fs.readFileSync(path.join(__dirname,'../ui/page-evidence.js'),'utf8');
const url='https://evidence.example.invalid/synthetic';
const fixture=`<!doctype html><meta charset=utf-8><style>
 body{margin:0;font:16px sans-serif}
 .secretClip{position:absolute;width:1px;height:1px;overflow:hidden;}
</style>
<div id=first>🚲 <span id=q>Книга 🧾</span></div>
<div id=second>Other <strong>literal</strong> line</div>
<div hidden>HIDDEN_SENTINEL</div>
<div style="display:none">DISPLAY_SENTINEL</div>
<div style="visibility:hidden">VISIBILITY_SENTINEL</div>
<div style="opacity:0"><span>OPACITY_SENTINEL</span></div>
<div aria-hidden="true">ARIA_SENTINEL</div>
<div style="color:transparent">TRANSPARENT_SENTINEL</div>
<div style="font-size:0">ZERO_FONT_SENTINEL</div>
<form><p>FORM_SENTINEL</p><label>Name <input value="INPUT_SENTINEL"></label>
<input type=password value="PASSWORD_SENTINEL"><textarea>TEXTAREA_SENTINEL</textarea><select><option>OPTION_SENTINEL</option></select></form>
<div contenteditable=true>EDITABLE_SENTINEL</div>
<div role=textbox>ARIA_EDIT_SENTINEL</div>
<details><summary>Summary</summary>DETAILS_SENTINEL</details>
<script type="application/json">SCRIPT_SENTINEL</script>
<iframe srcdoc="<p>FRAME_SENTINEL</p>"></iframe>
<div style="height:1800px"></div><p id=far>遠く ₽39,95</p>
`;
let tests=0;
(async()=>{
 const browser=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  const page=await browser.newPage({viewport:{width:700,height:500}});
  const network=[];
  await page.route('**/*',async route=>{
    const request=route.request();network.push(request.url());
    if(request.url()===url) await route.fulfill({contentType:'text/html; charset=utf-8',body:fixture});
    else await route.abort();
  });
  await page.goto(url);
  const request=(action,fields={})=>page.evaluate(({src,args})=>(new Function('return ('+src+')'))()(args),{src,args:{url,action,...fields}});
  const choose=(selector,from=0,to=null)=>page.locator(selector).evaluate((el,{from,to})=>{
    const n=el.firstChild,r=document.createRange();r.setStart(n,from);r.setEnd(n,to??n.length);
    const s=getSelection();s.removeAllRanges();s.addRange(r);
  },{from,to});
  const run=async(name,fn)=>{await fn();tests++;console.log('PASS '+name)};
  await run('explicit eligible literal snapshot excludes hidden, forms, frames and editable text; no network',async()=>{
    const before=network.length;
    const s=await request('snapshot');
    assert.equal(s.status,'ok');assert.equal(s.url,url);
    assert.match(s.text,/🚲 Книга 🧾/u); assert.match(s.text,/Other literal line/u);assert.match(s.text,/Summary/u);assert.match(s.text,/遠く ₽39,95/u);
    assert.doesNotMatch(s.text,/SENTINEL/);
    assert.equal(network.length,before);
  });
  await run('actual non-ASCII selection and no-selection return distinct results',async()=>{
    await choose('#q',0,8);
    assert.deepEqual(await request('selection'),{status:'ok',url,text:'Книга 🧾'});
    await page.evaluate(()=>getSelection().removeAllRanges());
    assert.equal((await request('selection')).status,'ineligible');
  });
  await run('selection across inline nodes is literal and actual Range only',async()=>{
    await page.evaluate(()=>{
      const row=document.querySelector('#second'),r=new Range();
      r.setStart(row.firstChild,2);r.setEnd(row.lastChild,3);getSelection().removeAllRanges();getSelection().addRange(r)
    });
    assert.deepEqual(await request('selection'),{status:'ok',url,text:'her literal li'});
  });
  await run('programmatic selection of hidden, password/textarea, contenteditable and excluded descendants is rejected',async()=>{
    for(const selector of ['[hidden]','[style="display:none"]','[style="visibility:hidden"]','[style="opacity:0"] span','[aria-hidden]','[style="color:transparent"]','[style="font-size:0"]','form p','textarea','option','[contenteditable]','[role=textbox]']){
      await choose(selector);const r=await request('selection');
      assert.notEqual(r.status,'ok',selector);assert.equal('text' in r,false,selector);
    }
    await page.locator('input[type=password]').focus();await page.locator('input[type=password]').selectText();
    const r=await request('selection');assert.notEqual(r.status,'ok');assert.equal('text' in r,false);
  });
  await run('selection crossing an excluded subtree is rejected',async()=>{
    await page.evaluate(()=>{
      const r=new Range();r.setStart(document.querySelector('#second').firstChild,0);r.setEnd(document.querySelector('details summary').firstChild,7);
      getSelection().removeAllRanges();getSelection().addRange(r)
    });
    assert.notEqual((await request('selection')).status,'ok');
  });
  await run('same-document quote location validates full fresh text and rechecks uniqueness before scroll',async()=>{
    const literal='遠く ₽39,95',s=await request('snapshot');assert.equal(s.status,'ok');
    const start=s.text.indexOf(literal),args={literal,expected:s.text,start,end:start+literal.length};
    assert(start>=0);
    assert.equal(await page.evaluate(()=>scrollY),0);
    assert.equal((await request('locate',args)).status,'ok');
    assert((await page.evaluate(()=>scrollY))>200);
    await page.evaluate(()=>scrollTo(0,0));
    await page.evaluate(()=>{document.querySelector('#far').textContent='変更';});
    assert.equal((await request('locate',args)).status,'stale');
    assert.equal(await page.evaluate(()=>scrollY),0);
    await page.evaluate(()=>{document.querySelector('#far').textContent='遠く ₽39,95';document.body.append(document.querySelector('#far').cloneNode(true));});
    const dup=await request('snapshot');assert.equal(dup.status,'ok');const n=dup.text.indexOf(literal);
    assert.equal((await request('locate',{...args,expected:dup.text,start:n,end:n+literal.length})).status,'ambiguous');
    assert.equal(await page.evaluate(()=>scrollY),0);
    await page.evaluate(()=>document.querySelectorAll('#far')[1].remove());
  });
  await run('wrong URL, offset, iframe and unsupported actions reject without reading or scrolling',async()=>{
    let r=await request('snapshot',{url:url+'#stale'});assert.equal(r.status,'stale');assert.equal('text' in r,false);
    const s=await request('snapshot'); assert.notEqual((await request('locate',{expected:s.text,literal:'Книга',start:0,end:5})).status,'ok');
    const frame=page.frames()[1];
    r=await frame.evaluate(({src})=>(new Function('return ('+src+')'))()({url:location.href,action:'snapshot'}),{src});assert.equal(r.status,'ineligible');
    assert.equal((await request('not-a-command')).status,'ineligible');
    assert.equal(await page.evaluate(()=>scrollY),0);
  });
  await run('unbounded data, clipped mixed text and unsupported closed-shadow components do not return partial text',async()=>{
    await page.evaluate(()=>{const x=document.createElement('p');x.id='huge';x.textContent='x'.repeat(32769);document.body.append(x)});
    let r=await request('snapshot');assert.equal(r.status,'limit');assert.equal('text' in r,false);
    await page.evaluate(()=>document.querySelector('#huge').remove());
    await page.evaluate(()=>{const x=document.createElement('div');x.id='clipped';x.style.cssText='width:20px;overflow:hidden;white-space:nowrap';x.textContent='VISIBLE_PREFIX HIDDEN_OVERFLOW_SUFFIX';document.body.append(x)});
    r=await request('snapshot');assert.equal(r.status,'incomplete');assert.equal('text' in r,false);
    await page.evaluate(()=>document.querySelector('#clipped').remove());
    await page.evaluate(()=>{const x=document.createElement('unknown-card');x.id='shadow';x.attachShadow({mode:'closed'}).innerHTML='<p>SHADOW_SENTINEL</p>';document.body.append(x)});
    r=await request('snapshot');assert.equal(r.status,'incomplete');assert.equal('text' in r,false);
    await page.evaluate(()=>document.querySelector('#shadow').remove());
  });
  await run('narrow viewport layout, no site markup or selection mutation during read',async()=>{
    await page.setViewportSize({width:390,height:420});await page.evaluate(()=>document.activeElement.blur());await choose('#q',0,8);
    const before=await page.evaluate(()=>[document.body.innerHTML,getSelection().toString(),scrollY]);
    assert.equal((await request('selection')).text,'Книга 🧾');
    const s=await request('snapshot');assert.equal(s.status,'ok');assert.doesNotMatch(s.text,/SENTINEL/);
    assert.deepEqual(await page.evaluate(()=>[document.body.innerHTML,getSelection().toString(),scrollY]),before);
  });
  await run('actual mouse selection and rendered BR range remain eligible across inline fragments',async()=>{
    await page.evaluate(()=>{const x=document.createElement('p');x.id='breaks';x.innerHTML='<span>Left</span><br><span>Right</span>';document.body.append(x)});
    await page.locator('#q').scrollIntoViewIfNeeded();
    const b=await page.locator('#q').boundingBox();
    await page.mouse.move(b.x+1,b.y+b.height/2);await page.mouse.down();
    await page.mouse.move(b.x+b.width-1,b.y+b.height/2,{steps:10});await page.mouse.up();
    assert.match((await request('selection')).text,/Книга/u);
    await page.evaluate(()=>{
      const row=document.querySelector('#breaks'),r=new Range();
      r.setStart(row.firstChild.firstChild,0);r.setEnd(row.lastChild.firstChild,5);
      getSelection().removeAllRanges();getSelection().addRange(r)
    });
    const selected=await request('selection');
    assert.equal(selected.status,'ok');assert.equal(selected.text,'Left\nRight');
    const snapshot=await request('snapshot');assert.equal(snapshot.status,'ok');
    const start=snapshot.text.indexOf(selected.text);
    assert.equal((await request('locate',{expected:snapshot.text,literal:selected.text,start,end:start+selected.text.length})).status,'ok');
    await page.evaluate(()=>{document.querySelector('#breaks').remove();scrollTo(0,0)});
  });
  await run('masked CSS value and inaccessible role never become text-read candidates',async()=>{
    await page.evaluate(()=>{
      const div=document.createElement('div');div.id='masked';div.style.webkitTextSecurity='disc';div.textContent='MASK_SENTINEL';document.body.append(div);
      const editable=document.createElement('div');editable.id='roles';editable.setAttribute('role','textbox searchbox');editable.textContent='ROLE_SENTINEL';document.body.append(editable);
      const original=CharacterData.prototype.substringData;
      CharacterData.prototype.substringData=function(...args){
        if(this.parentElement?.closest('form,[contenteditable],[hidden],#masked,#roles'))throw Error('forbidden read');
        return original.apply(this,args)
      };
      window.restoreEvidenceFixture=()=>{CharacterData.prototype.substringData=original;document.querySelector('#masked').remove();document.querySelector('#roles').remove()};
    });
    try{
      const s=await request('snapshot');assert.equal(s.status,'ok');assert.doesNotMatch(s.text,/SENTINEL/);
      for(const selector of ['#masked','#roles']){await choose(selector);assert.notEqual((await request('selection')).status,'ok')}
    }finally{await page.evaluate(()=>window.restoreEvidenceFixture())}
  });
  await run('active frame, modal and traversal overflow fail without returning partial data',async()=>{
    await choose('#q');await page.locator('iframe').evaluate(el=>el.focus());
    assert.equal((await request('selection')).status,'ineligible');
    await page.evaluate(()=>document.activeElement.blur());
    await page.evaluate(()=>{const dialog=document.createElement('dialog');dialog.id='modal';dialog.innerHTML='<p>modal</p>';document.body.append(dialog);dialog.showModal()});
    let s=await request('snapshot');assert.equal(s.status,'incomplete');assert.equal('text' in s,false);
    await page.evaluate(()=>{document.querySelector('#modal').close();document.querySelector('#modal').remove()});
    await page.evaluate(()=>{const x=document.createElement('div');x.id='many';for(let i=0;i<6100;i++)x.append(document.createElement('i'));document.body.append(x)});
    s=await request('snapshot');assert.equal(s.status,'limit');assert.equal('text' in s,false);
    await page.evaluate(()=>document.querySelector('#many').remove());
  });
  await run('horizontal off-screen quote only reports success when viewport reaches its range',async()=>{
    await page.setViewportSize({width:390,height:420});
    await page.evaluate(()=>{const x=document.createElement('p');x.id='horizontal';x.style.cssText='width:max-content;margin-left:900px';x.textContent='horizontal quote';document.body.append(x);scrollTo(0,0)});
    const snap=await request('snapshot'),literal='horizontal quote';assert.equal(snap.status,'ok');
    const start=snap.text.indexOf(literal);
    assert.equal((await request('locate',{expected:snap.text,literal,start,end:start+literal.length})).status,'ok');
    const box=await page.locator('#horizontal').boundingBox();
    assert(box.x>=0&&box.x<390);
    await page.evaluate(()=>{document.querySelector('#horizontal').remove();scrollTo(0,0)});
  });
  await run('locate reveals an exact quote behind a hit-testable fixed header or reports incomplete',async()=>{
    const literal='Header-covered quote', beforeNetwork=network.length;
    await page.evaluate(literal=>{
      const fixed=document.createElement('div');fixed.id='quote-fixed-cover';
      fixed.style.cssText='position:fixed;z-index:1000;top:0;left:0;right:0;height:110px;background:#234';
      const quote=document.createElement('p');quote.id='quote-covered-anchor';quote.textContent=literal;
      const tail=document.createElement('div');tail.id='quote-covered-tail';tail.style.height='1000px';
      document.body.append(quote,tail,fixed);
      scrollTo(0,scrollY+quote.getBoundingClientRect().top-28);
    },literal);
    const hit=()=>page.locator('#quote-covered-anchor').evaluate(el=>{
      const r=new Range();r.selectNodeContents(el);const box=r.getClientRects()[0];
      return [document.elementFromPoint((box.left+box.right)/2,(box.top+box.bottom)/2)?.id,scrollY];
    });
    const [before,y]=await hit();assert.equal(before,'quote-fixed-cover');assert(y>200);
    const snap=await request('snapshot');assert.equal(snap.status,'ok');
    const start=snap.text.indexOf(literal);assert(start>=0);
    const args={expected:snap.text,literal,start,end:start+literal.length};
    const markup=await page.evaluate(()=>document.body.innerHTML);
    const r=await request('locate',args);
    assert.equal(r.status,'ok');
    assert.equal((await hit())[0],'quote-covered-anchor','located cannot leave every tested point under the visible fixed header');
    assert.equal(await page.evaluate(()=>document.body.innerHTML),markup);
    await page.evaluate(()=>{document.querySelector('#quote-fixed-cover').style.height='100vh'});
    const impossible=await request('locate',args);
    assert.equal(impossible.status,'incomplete','full viewport cover must not claim successful reveal');
    assert.equal((await hit())[0],'quote-fixed-cover');
    // A hit-testable but transparent box is not proof that the glyph is covered.
    await page.evaluate(()=>{document.querySelector('#quote-fixed-cover').style.backgroundColor='transparent'});
    for (const style of [{backgroundColor:'transparent'}, {backgroundColor:'rgba(35,52,68,0.5)'},
      {backgroundColor:'#234',opacity:'0.5'}, {backgroundColor:'#234',opacity:'1',borderRadius:'20px'}]) {
      await page.locator('#quote-fixed-cover').evaluate((el,style)=>Object.assign(el.style,style),style);
      const beforeY=(await hit())[1];
      assert.equal((await request('locate',args)).status,'ok');
      assert.equal((await hit())[1],beforeY,'do not re-center based on an unclassified hit-test box');
    }
    await page.evaluate(()=>{for(const id of ['quote-fixed-cover','quote-covered-anchor','quote-covered-tail'])document.getElementById(id).remove();scrollTo(0,0)});
    assert.equal(network.length,beforeNetwork);
  });
  await run('locate recognizes an ordinary sticky header even when its child receives the hit',async()=>{
    const literal='Sticky-covered quote', beforeNetwork=network.length;
    await page.evaluate(literal=>{
      const header=document.createElement('div');header.id='quote-sticky-cover';
      header.style.cssText='position:sticky;z-index:1000;top:0;height:110px;background:#234';
      const child=document.createElement('span');child.id='quote-sticky-child';child.style.cssText='display:block;width:100%;height:100%';
      header.append(child);document.body.prepend(header);
      const quote=document.createElement('p');quote.id='quote-sticky-anchor';quote.textContent=literal;
      const tail=document.createElement('div');tail.id='quote-sticky-tail';tail.style.height='1000px';
      document.body.append(quote,tail);scrollTo(0,scrollY+quote.getBoundingClientRect().top-28);
    },literal);
    const hit=()=>page.locator('#quote-sticky-anchor').evaluate(el=>{
      const r=new Range();r.selectNodeContents(el);const b=r.getClientRects()[0];
      return document.elementFromPoint((b.left+b.right)/2,(b.top+b.bottom)/2)?.id;
    });
    assert.equal(await hit(),'quote-sticky-child');
    const s=await request('snapshot');assert.equal(s.status,'ok');
    const start=s.text.indexOf(literal);assert(start>=0);
    assert.equal((await request('locate',{expected:s.text,literal,start,end:start+literal.length})).status,'ok');
    assert.equal(await hit(),'quote-sticky-anchor');
    await page.evaluate(()=>{for(const id of ['quote-sticky-cover','quote-sticky-anchor','quote-sticky-tail'])document.getElementById(id).remove();scrollTo(0,0)});
    assert.equal(network.length,beforeNetwork);
  });
  console.log('page evidence Chromium:',tests,'groups passed');
 }finally{await browser.close()}
})().catch(error=>{console.error(error);process.exit(1)});
