'use strict';
// Exercise the native driver's own geometry probe against real toolbar/dock CSS and clicks.
// This local Chromium check is not evidence of a Windows/WebView2 run.
const assert=require('node:assert/strict'),fs=require('node:fs');
const {chromium}=require('playwright');
const probe=fs.readFileSync('tools/nav-workflow-hit.js','utf8');
const documentFor=file=>fs.readFileSync('ui/'+file+'.html','utf8')
  .replace('/* APPEARANCE_SCRIPT */',()=>fs.readFileSync('ui/appearance.js','utf8'));
const nextFrame=p=>p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(resolve)));
function sample(p,sel,started=false,origin=null,dockWidth=null){
  return p.evaluate(probe+'('+[sel,started,origin,true,dockWidth].map(x=>JSON.stringify(x)).join(',')+')');
}
async function prepare(p,sel,dockWidth=null){
  let last;
  for(let i=0;i<60;i++){
    const v=await sample(p,sel,false,null,dockWidth);
    if(Array.isArray(v)&&last&&v[3]>last[3]&&[0,1,4,5].every(k=>v[k]===last[k]))return v;
    last=Array.isArray(v)?v:null;
    await nextFrame(p);
  }
  assert.fail('No rendered stable hit target: '+sel);
}
async function dispatch(c,down,xy){
  await c.send('Input.dispatchMouseEvent',{type:down?'mousePressed':'mouseReleased',x:xy[0],y:xy[1],button:'left',buttons:down?1:0,clickCount:1});
}
async function click(p,c,sel){
  const a=await prepare(p,sel);
  await dispatch(c,true,a);
  const b=await sample(p,sel,true,a.slice(0,2));
  assert(Array.isArray(b)&&Math.abs(a[0]-b[0])<=.5&&Math.abs(a[1]-b[1])<=.5,'release guard');
  await dispatch(c,false,a);
}
async function surface(browser,file,width,height,motion){
  const p=await browser.newPage({viewport:{width,height},reducedMotion:motion});
  await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};});
  await p.setContent(documentFor(file));
  await p.evaluate(()=>{window.events=[];for(const type of ['pointerdown','pointerup','click'])document.addEventListener(type,e=>events.push([type,e.isTrusted,e.target.closest('button')?.id||e.target.closest('button')?.dataset.action]),true);});
  return [p,await p.context().newCDPSession(p)];
}
// Only the host reaction is replayed: wait for the actual dock's debounced IPC, then
// apply the native 54 -> 176 CSS-px default left peek to the real Chromium surface.
async function peek(p){
  await p.waitForFunction(()=>sent.some(m=>m.action==='dock_expanded'&&m.open&&m.peek));
  await p.setViewportSize({width:176,height:680});
  await p.evaluate(()=>window.dockUpdate({position:'left',expanded:true,manual:false}));
}
async function testPeek(browser){
  const sel='[data-action=show_tools]';
  for(const approach of [false,true]){
    const [p,c]=await surface(browser,'dock',54,680,'no-preference');
    try{
      const a=await prepare(p,sel);
      if(!approach){
        // A press arriving from outside also generates mouseenter. If the owner
        // handles peek before release, two stable pre-press frames were insufficient.
        await dispatch(c,true,a);await peek(p);
        const hit=await sample(p,sel,true,a.slice(0,2));
        assert(Array.isArray(hit)&&Math.abs(a[0]-hit[0])>.5&&Math.abs(a[1]-hit[1])<=.5);
        assert.deepEqual(await p.evaluate(()=>events),[['pointerdown',true,'show_tools']]);
        console.log('REPRO late dock peek would invalidate held press:',a[0],'->',hit[0]);
        continue; // never release at the new or stale coordinates
      }
      await c.send('Input.dispatchMouseEvent',{type:'mouseMoved',x:a[0],y:a[1],buttons:0});
      assert.equal(await sample(p,sel,false,null,176),'peek','unsettled host viewport cannot be pressed');
      await peek(p);
      const b=await prepare(p,sel,176);
      assert.deepEqual(await p.evaluate(()=>events),[],'approach/expansion never activates Tools');
      assert(Math.abs(a[0]-b[0])>.5);
      await dispatch(c,true,b);
      const hit=await sample(p,sel,true,b.slice(0,2),176);
      assert(Array.isArray(hit)&&Math.abs(hit[0]-b[0])<=.5&&Math.abs(hit[1]-b[1])<=.5);
      await dispatch(c,false,b);
      assert.deepEqual(await p.evaluate(()=>events),['pointerdown','pointerup','click'].map(t=>[t,true,'show_tools']));
      assert.deepEqual(await p.evaluate(()=>sent.filter(m=>m.action==='show_tools')),[{action:'show_tools'}]);
      console.log('PASS owned dock approach: settled peek before exactly one trusted Tools click');
    }finally{await p.close();}
  }
}
async function run(){
 const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});
 try{
  console.log('Chromium',browser.version());
  await testPeek(browser);
  for(const [width,motion] of [[1268,'no-preference'],[800,'reduce']]){
   const [dock,dc]=await surface(browser,'dock',54,680,motion),[p,c]=await surface(browser,'toolbar',width,788,motion);
   try{
    if(width>960){
      await click(p,c,'#work-center-shortcut');assert(await p.locator('#work-center').isVisible());
      assert.deepEqual(await p.evaluate(()=>events.slice(-3)),['pointerdown','pointerup','click'].map(t=>[t,true,'work-center-shortcut']));
      await click(p,c,'#work-center .close-panel');
    }else assert(await p.locator('#work-center-shortcut').isHidden());
    await click(dock,dc,'[data-action=show_tools]');
    assert.deepEqual(await dock.evaluate(()=>sent.filter(s=>s.action==='show_tools')),[{action:'show_tools'}]);
    assert.deepEqual(await dock.evaluate(()=>events.slice(-3)),['pointerdown','pointerup','click'].map(t=>[t,true,'show_tools']));
    // Replay only the owner's normal reaction to that real kiosk click in our separate Chromium page.
    const animated=await p.evaluate(()=>{
      window.openPanel('tools');const a=document.querySelector('#tools').getAnimations().find(x=>x.animationName==='panel-in');
      if(!a)return false;
      a.updatePlaybackRate(0);a.currentTime=0;window.testPanelAnimation=a;return true;
    });
    assert.equal(animated,motion==='no-preference');
    if(animated){
      const box=await p.locator('#tool-work-center').boundingBox();
      assert.equal(await sample(p,'#tool-work-center'),'motion');
      await p.evaluate(()=>{testPanelAnimation.currentTime=150;});
      const end=await p.locator('#tool-work-center').boundingBox();
      assert(Math.abs(end.y-box.y)>.5,'old driver would release at a different center');
      assert.equal(await sample(p,'#tool-work-center'),'motion');
      assert.equal(await p.evaluate(()=>events.filter(e=>e[2]==='tool-work-center').length),0);
      await p.evaluate(()=>{testPanelAnimation.playbackRate=1;testPanelAnimation.finish();});
    }
    await click(p,c,'#tool-work-center');
    assert(await p.locator('#work-center').isVisible());
    assert.deepEqual(await p.evaluate(()=>events.slice(-3)),['pointerdown','pointerup','click'].map(t=>[t,true,'tool-work-center']));
    console.log('PASS trusted Tools and Work Center clicks, real route, width',width,'motion',motion);
   }finally{await dock.close();await p.close();}
  }
  for(const kind of ['horizontal drift','replaced','occluded']){
    const [p,c]=await surface(browser,'toolbar',1268,788,'reduce');
    try{
      await p.evaluate(()=>window.openPanel('tools'));
      const sel='#tool-work-center',v=await prepare(p,sel);await dispatch(c,true,v);
      await p.locator(sel).evaluate((el,k)=>{
        if(k==='horizontal drift')el.style.translate='4px';
        else if(k==='replaced')el.replaceWith(el.cloneNode(true));
        else {const cover=document.createElement('div');Object.assign(cover.style,{position:'fixed',inset:'0',zIndex:'2147483647'});document.body.append(cover);}
      },kind);
      const hit=await sample(p,sel,true,v.slice(0,2));
      if(kind==='horizontal drift')assert(Array.isArray(hit)&&Math.abs(v[0]-hit[0])>.5);
      else assert.equal(hit,kind);
      assert.deepEqual(await p.evaluate(()=>events.filter(e=>e[2]==='tool-work-center')),[['pointerdown',true,'tool-work-center']]);
      assert(await p.locator('#work-center').isHidden());console.log('PASS post-press',kind,'is not a valid release');
    }finally{await p.close();}
  }
 }finally{await browser.close();}
}
module.exports={run};
if(require.main===module)run().catch(e=>{console.error(e);process.exitCode=1});
