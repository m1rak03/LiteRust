'use strict';
const fs=require('node:fs'),assert=require('node:assert/strict'),{chromium}=require('playwright');
const read=p=>fs.readFileSync(p,'utf8');
const html=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',()=>read('ui/appearance.js')).replace('/* CHECKPOINT_SCRIPT */',()=>read('ui/task-checkpoint.js'));
(async()=>{const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM});try{
 for(const [lang,width] of [['en',1120],['ru',390],['ru',1120],['en',390],['ru',320],['en',320]]){
  const p=await browser.newPage({viewport:{width,height:800}}),requests=[],errors=[];
  p.on('request',r=>requests.push(r.url()));p.on('pageerror',e=>errors.push(e.message));
  await p.goto('about:blank');await p.clock.install();await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
  await p.setContent(html.replace('<html lang="ru"','<html lang="'+lang+'"'));
  const info=p.locator('#tab-observation'),label=info.locator('output'),button=info.getByRole('button');
  assert.equal(await info.count(),1,'Tools must contain a browser-owned current tab observation');
  await p.evaluate(()=>{window.base={...state,url:'https://fixture.invalid/',active:0,tabs:[{id:8,title:'Current'}],current_workspace:4,current_profile:'fixture-profile',translation_document:{tab:8,view:17,navigation:22},private_mode:false};browserUpdate(base);window.openPanel('tools')});
  const update=c=>p.evaluate(c=>browserUpdate({...base,tab_observation:c}),c);
  await update({key:null,age_secs:null});assert(await info.isVisible());assert(await button.isDisabled());
  assert.match(await label.innerText(),lang==='en'?/unknown/i:/неизвестно/i);
  const snapshot={key:'1:4:8:17:22:3',age_secs:116,identity:{workspace:4,document:{tab:8,view:17,navigation:22}}};await update(snapshot);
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
  // Two independently observed documents may both be busy (no reload key).
  // Neither matching address nor matching rounded observation seconds proves
  // this is the same underlying document.
  await p.evaluate(()=>browserUpdate({...base,translation_document:{tab:8,view:17,navigation:23},
    tab_observation:{key:null,age_secs:59,identity:{workspace:4,document:{tab:8,view:17,navigation:23}}}}));
  assert(await button.isDisabled());
  await p.clock.fastForward(61000);
  assert.match(await label.innerText(),lang==='en'?/2 min ago/:/2 мин назад/);
  await p.evaluate(()=>{window.busyOther={...base,tabs:[{id:9,title:'Other'}],translation_document:{tab:9,view:18,navigation:1},
    tab_observation:{key:null,age_secs:59,identity:{workspace:4,document:{tab:9,view:18,navigation:1}}}};browserUpdate(busyOther)});
  assert.match(await label.innerText(),lang==='en'?/under a minute ago/i:/меньше минуты назад/i);
  assert(await button.isDisabled());
  await p.clock.fastForward(61000);
  assert.match(await label.innerText(),lang==='en'?/2 min ago/:/2 мин назад/);
  await p.evaluate(()=>browserUpdate({...busyOther,tab_observation:{...busyOther.tab_observation,key:'1:4:9:18:1:4'}}));
  assert(!(await button.isDisabled()));
  assert.match(await label.innerText(),lang==='en'?/2 min ago/:/2 мин назад/);
  await p.evaluate(()=>browserUpdate(busyOther));
  assert(await button.isDisabled());
  assert.match(await label.innerText(),lang==='en'?/2 min ago/:/2 мин назад/);
  // A same-key-null successful reload in the same tab is a new document.
  await p.evaluate(()=>browserUpdate({...busyOther,translation_document:{tab:9,view:18,navigation:2},
    tab_observation:{key:null,age_secs:59,identity:{workspace:4,document:{tab:9,view:18,navigation:2}}}}));
  assert.match(await label.innerText(),lang==='en'?/under a minute ago/i:/меньше минуты назад/i);
  // A replacement of the same tab's controller also starts a distinct age.
  await p.clock.fastForward(61000);
  await p.evaluate(()=>browserUpdate({...busyOther,translation_document:{tab:9,view:19,navigation:2},
    tab_observation:{key:null,age_secs:59,identity:{workspace:4,document:{tab:9,view:19,navigation:2}}}}));
  assert.match(await label.innerText(),lang==='en'?/under a minute ago/i:/меньше минуты назад/i);
  // A stale age/permit from a different document, workspace or selected tab
  // is not a valid local display identity and must never issue a refresh.
  await p.evaluate(()=>browserUpdate({...busyOther,translation_document:{tab:9,view:18,navigation:2},
    tab_observation:{...busyOther.tab_observation,key:'stale'}}));
  assert.match(await label.innerText(),lang==='en'?/unknown/i:/неизвестно/i);
  assert(await button.isDisabled());
  await p.evaluate(()=>browserUpdate({...busyOther,current_workspace:5,tab_observation:{...busyOther.tab_observation,key:'stale'}}));
  assert.match(await label.innerText(),lang==='en'?/unknown/i:/неизвестно/i);
  assert(await button.isDisabled());
  await p.evaluate(()=>browserUpdate({...busyOther,tabs:[{id:10,title:'Foreign'}],tab_observation:{...busyOther.tab_observation,key:'stale'}}));
  assert.match(await label.innerText(),lang==='en'?/unknown/i:/неизвестно/i);
  assert(await button.isDisabled());
  await p.evaluate(()=>browserUpdate({...busyOther,tab_observation:{key:'missing',age_secs:9}}));
  assert.match(await label.innerText(),lang==='en'?/unknown/i:/неизвестно/i);
  assert(await button.isDisabled());
  await p.evaluate(()=>document.querySelector('#tab-observation button').click());
  assert.equal(await p.evaluate(()=>sent.filter(s=>s.action==='tab_observation_refresh').length),1);
  // A second tab with the exact same address and no evidence must be unknown.
  await p.evaluate(()=>browserUpdate({...base,tabs:[{id:9,title:'Other'}],tab_observation:{key:null,age_secs:null}}));
  assert(await button.isDisabled());assert.match(await label.innerText(),lang==='en'?/unknown/i:/неизвестно/i);
  await p.evaluate(()=>browserUpdate({...base,private_mode:true,tab_observation:{key:'invalid',age_secs:9}}));
  assert(await info.isHidden());assert.equal(await label.textContent(),'');
  await p.evaluate(()=>{window.openPanel(null);document.querySelector('#tab-observation button').click()});
  assert.equal(await p.evaluate(()=>sent.filter(s=>s.action==='tab_observation_refresh').length),1);
  assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);await p.close();console.log('PASS current tab:',lang,width,'age advances, distinct tab/view/navigation, permit independent, stale/unknown/private, keyboard, no passive IPC/network');
 }
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1});
