'use strict';
// Cross-platform preflight of the fixture documents and CDP input semantics.
// Does NOT simulate the native host, save a profile or prove WebView2.
const assert=require('node:assert/strict'), {chromium}=require('playwright');
const {fixtureServer}=require('./test-nav-workflows-windows.cjs');
(async()=>{
 const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});
 try{
  for(const [kind,route] of [['smart','form'],['evidence','evidence'],['checkpoint','scroll']]){
   const nonce='ab'.repeat(16), h=await fixtureServer(nonce,kind), p=await browser.newPage();
   try{
    await p.goto('http://127.0.0.1:'+h.port+'/'+nonce+'/'+route);
    const cdp=await p.context().newCDPSession(p);
    if(kind==='checkpoint'){
     const xy=await p.evaluate(()=>[scrollY,(scrollTo(0,519),scrollY),(scrollTo(0,147),scrollY)]);
     assert.deepEqual(xy,[0,519,147]);
    }else{
     await p.evaluate(()=>{window.seen=[];for(const type of ['input','dblclick'])addEventListener(type,e=>window.seen.push([e.type,e.isTrusted]),true);});
     const selector=kind==='smart'?'#draft':'#quotation',n=kind==='smart'?1:2;
     for(let i=0;i<2*n;i++){
      const {x,y}=await p.locator(selector).evaluate(el=>{
       const r=el.getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2;
       if(!el.contains(document.elementFromPoint(x,y)))throw Error('Bad fixture hit target');
       return {x,y};
      });
      const down=i%2===0;
      await cdp.send('Input.dispatchMouseEvent',{type:down?'mousePressed':'mouseReleased',button:'left',buttons:down?1:0,clickCount:1+Math.floor(i/2),x,y});
     }
     if(kind==='smart'){
      assert.equal(await p.evaluate(()=>document.activeElement.id),'draft');
      await cdp.send('Input.insertText',{text:'Owned unsaved fixture'});
      assert.equal(await p.locator('#draft').inputValue(),'Owned unsaved fixture');
      assert.deepEqual(await p.evaluate(()=>seen),[['input',true]]);
     }else{
      assert.equal(await p.evaluate(()=>getSelection().toString()),'Bluejayquartz');
      assert.deepEqual(await p.evaluate(()=>seen),[['dblclick',true]]);
     }
    }
    assert.deepEqual(h.hits,[route]);console.log('PASS Chromium fixture input:',kind);
   }finally{await p.close();await h.close();}
  }
 }finally{await browser.close()}
 await require('./test-nav-workflow-hit.cjs').run();
})().catch(e=>{console.error(e);process.exitCode=1});
