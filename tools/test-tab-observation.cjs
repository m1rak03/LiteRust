'use strict';
const fs=require('node:fs'),assert=require('node:assert/strict'),{chromium}=require('playwright');
const read=p=>fs.readFileSync(p,'utf8');
const html=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',()=>read('ui/appearance.js')).replace('/* CHECKPOINT_SCRIPT */',()=>read('ui/task-checkpoint.js'));
(async()=>{const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM});try{
 for(const [lang,width] of [['en',1120],['ru',390]]){
  const p=await browser.newPage({viewport:{width,height:800}}),requests=[],errors=[];
  p.on('request',r=>requests.push(r.url()));p.on('pageerror',e=>errors.push(e.message));
  await p.goto('about:blank');await p.clock.install();await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
  await p.setContent(html.replace('<html lang="ru"','<html lang="'+lang+'"'));
  const info=p.locator('#tab-observation'),label=info.locator('output'),button=info.getByRole('button');
  assert.equal(await info.count(),1,'Tools must contain a browser-owned current tab observation');
  await p.evaluate(()=>{window.base={...state,url:'https://fixture.invalid/',active:0,tabs:[{id:8,title:'Current'}],current_workspace:4,private_mode:false};browserUpdate(base);window.openPanel('tools')});
  const update=c=>p.evaluate(c=>browserUpdate({...base,tab_observation:c}),c);
  await update({key:null,age_secs:null});assert(await info.isVisible());assert(await button.isDisabled());
  assert.match(await label.innerText(),lang==='en'?/unknown/i:/неизвестно/i);
  const snapshot={key:'1:4:8:17:22:3',age_secs:116};await update(snapshot);
  const sameChanges=await p.evaluate(s=>{
    const box=document.getElementById('tab-observation'),observer=new MutationObserver(()=>{});
    observer.observe(box,{attributes:true,subtree:true,childList:true,characterData:true});
    browserUpdate({...base,tab_observation:{...s}});
    const n=observer.takeRecords().length;observer.disconnect();return n;
  },snapshot);
  assert.equal(sameChanges,0,'Repeated identical updates must not churn the selected tab card');
  const focus=await p.evaluate(()=>document.activeElement.id);
  assert.match(await label.innerText(),lang==='en'?/1 min ago/:/1 мин назад/);
  await p.clock.fastForward(61000);
  assert.match(await label.innerText(),lang==='en'?/2 min ago/:/2 мин назад/);
  assert.match(await info.innerText(),lang==='en'?/server.*unknown/i:/на сервере.*неизвестна/i);
  assert.equal(await p.evaluate(()=>document.activeElement.id),focus);
  assert.equal(await p.evaluate(()=>sent.some(s=>/refresh|reload|navigate/.test(s.action))),false);
  await button.focus();await button.press('Enter');
  assert.deepEqual(await p.evaluate(()=>sent.filter(s=>s.action==='tab_observation_refresh')),[{action:'tab_observation_refresh',key:snapshot.key}]);
  // A second tab with the exact same address and no evidence must be unknown.
  await p.evaluate(()=>browserUpdate({...base,tabs:[{id:9,title:'Other'}],tab_observation:{key:null,age_secs:null}}));
  assert(await button.isDisabled());assert.match(await label.innerText(),lang==='en'?/unknown/i:/неизвестно/i);
  await p.evaluate(()=>browserUpdate({...base,private_mode:true,tab_observation:{key:'invalid',age_secs:9}}));
  assert(await info.isHidden());assert.equal(await label.textContent(),'');
  await p.evaluate(()=>{window.openPanel(null);document.querySelector('#tab-observation button').click()});
  assert.equal(await p.evaluate(()=>sent.filter(s=>s.action==='tab_observation_refresh').length),1);
  assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);await p.close();console.log('PASS current tab:',lang,width,'age advances, unknown, private, keyboard, no passive IPC/network');
 }
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1});
