'use strict';
const fs=require('node:fs'),assert=require('node:assert/strict'),{chromium}=require('playwright');
const read=p=>fs.readFileSync(p,'utf8');
const html=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',()=>read('ui/appearance.js'))
 .replace('/* WORK_REMINDERS_SCRIPT */',()=>read('ui/work-reminders.js'))
 .replace('/* HEADING_CONTROL_SCRIPT */ null',()=>read('ui/split-heading-control.js'))
 .replace('/* SECTION_RAIL_SCRIPT */ null',()=>read('ui/section-rail.js'))
 .replace('/* PAGE_EVIDENCE_SCRIPT */',()=>read('ui/page-evidence-panel.js'))
 .replace('/* CHECKPOINT_SCRIPT */',()=>read('ui/task-checkpoint.js'));
(async()=>{const b=await chromium.launch({executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE,headless:true});try{
 for(const lang of ['ru','en'])for(const width of [320,390,690]){
  const p=await b.newPage({viewport:{width,height:172},reducedMotion:'reduce'}),errors=[],network=[];
  p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>network.push(r.url()));
  await p.goto('about:blank');await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
  await p.setContent(html.replace('<html lang="ru">','<html lang="'+lang+'">'));
  await p.evaluate(()=>{window.regular={...state,private_mode:false,current_workspace:1,url:'https://first.invalid/',
   active:0,tabs:[{id:1,title:'A'},{id:2,title:'B'}],live_ids:[1,2],
   goal_summary:{title:'Trip plan',checked:2,total:4,linked:2,marked:true},checkpoint_return:{key:'1:2',why:'Return',notes:'',observed_at:1,refreshable:true}};
   window.split={panes:[1,2],focus:'first',axis:'horizontal',percent:50,urls:['https://first.invalid/','https://second.invalid/']};
   browserUpdate(regular);pageEvidenceUpdate({private_mode:false,supported:true,scope:'1:1',revisit_badge:'missing',entries:[]});});
  const badge=p.locator('#work-due-badge');await p.evaluate(()=>workReminderUpdate({available:true,quiet:false,count:128,ticket:8}));
  assert.equal(await badge.count(),1);assert(await badge.isVisible());await p.locator('#reload').focus();
  const baseline=await p.evaluate(()=>sent.length);
  for(const rail of [false,true]){
   await p.evaluate(rail=>browserUpdate({...regular,split,heading_sync:{revision:rail?'22':'21',status:'on',rail}}),rail);
   assert(await badge.isVisible(),'due count must remain visible in the active normal split window');
   assert.equal(await badge.innerText(),'128');assert.match(await badge.getAttribute('aria-label'),lang==='ru'?/срок наступил: 128$/:/due: 128$/);
   assert(await p.locator('#address').isHidden(),'do not expose the ordinary address in split');
   assert.equal(await p.locator('.split-addresses').isVisible(),!rail);
   assert.equal(await p.evaluate(()=>document.activeElement.id),'reload');assert.equal(await p.evaluate(()=>sent.length),baseline);
   const clipped=await p.evaluate(()=>[...document.querySelectorAll('.controls button:not(:disabled)')].filter(el=>el.getClientRects().length).filter(el=>{
    const r=el.getBoundingClientRect(),hit=document.elementFromPoint(r.x+r.width/2,r.y+r.height/2);
    return r.left<0||r.right>innerWidth||r.top<43||r.bottom>108||!el.contains(hit);
   }).map(el=>el.id));assert.deepEqual(clipped,[],'badges must not cover other controls');
  }
  await badge.focus();await p.keyboard.press('Enter');
  assert(await p.locator('#work-center').isVisible());assert.equal(await p.evaluate(()=>document.activeElement.id),'work-due-dismiss');
  assert.equal(await p.evaluate(()=>sent.filter(x=>x.action==='appearance_panel'&&x.name==='work-center').length),1);
  await p.evaluate(()=>{openPanel(null);browserUpdate(regular)});
  assert(await badge.isVisible());assert(await p.locator('#address').isVisible());
  await p.evaluate(()=>browserUpdate({...regular,split}));await p.locator('#reload').focus();
  for(const value of [{available:true,count:128,quiet:true,ticket:9},{available:false,count:128,quiet:false,ticket:10},{available:true,count:0,quiet:false,ticket:11}]){
   await p.evaluate(v=>workReminderUpdate(v),value);assert(await badge.isHidden());assert.equal(await badge.textContent(),'');
   assert.equal(await p.evaluate(()=>document.activeElement.id),'reload');
  }
  await p.evaluate(()=>{browserUpdate({...regular,split,private_mode:true});workReminderUpdate({available:true,count:128,quiet:false,ticket:12})});
  assert(await badge.isHidden());assert.equal(await badge.getAttribute('aria-label'),'');
  assert.equal(await p.evaluate(()=>sent.some(m=>['navigate','new_tab','work_items_open'].includes(m.action))),false);
  assert.deepEqual(errors,[]);assert.deepEqual(network,[]);await p.close();
  console.log('PASS '+lang+'/'+width+': one visible anonymous 128-count in Split, with both address and section rows, no overlaps or focus theft, quiet/inactive/private suppression');
 }
}finally{await b.close()}})().catch(e=>{console.error(e);process.exitCode=1});
