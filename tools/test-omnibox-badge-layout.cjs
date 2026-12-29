'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs'),{chromium}=require('playwright');
const read=p=>fs.readFileSync(p,'utf8');
const html=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',()=>read('ui/appearance.js'))
 .replace('/* WORK_REMINDERS_SCRIPT */',()=>read('ui/work-reminders.js'))
 .replace('/* PAGE_EVIDENCE_SCRIPT */',()=>read('ui/page-evidence-panel.js'))
 .replace('/* CHECKPOINT_SCRIPT */',()=>read('ui/task-checkpoint.js'));
(async()=>{const b=await chromium.launch({executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE,headless:true});try{
 for(const lang of ['ru','en'])for(const width of [690,390,900,320,678,821,961]){
  const p=await b.newPage({viewport:{width,height:600},reducedMotion:'reduce'}),errors=[],requests=[];
  p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>requests.push(r.url()));
  await p.setContent(html.replace('<html lang="ru">','<html lang="'+lang+'">'));
  await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
   window.base={...state,private_mode:false,tabs:[{id:8,title:'Current'}],live_ids:[8],url:'https://local.invalid/guide',
      active:0,current_workspace:1,site_host:'local.invalid',network_blocking:true};
   browserUpdate(base);window.focusAddress();});
  const addr=p.locator('#address');
  await addr.fill('draft that must survive');
  await p.evaluate(()=>{browserUpdate({...base,goal_summary:{title:'Plan a long trip with other people',checked:19,total:21,linked:2,marked:true},
    checkpoint_return:{key:'w:2',why:'Return',notes:'',observed_at:15,refreshable:true}});
    pageEvidenceUpdate({private_mode:false,supported:true,can_capture:true,scope:'w:1',revisit_badge:'missing',entries:[]});
    workReminderUpdate({available:true,count:128,ticket:11,quiet:false});
  });
  assert.equal(await addr.inputValue(),'draft that must survive');assert.equal(await p.evaluate(()=>document.activeElement.id),'address');
  const r=await addr.boundingBox();assert(r.width>=(width===320?90:width===390?96:128),'all four badges must leave usable typing room at '+width+'px, got '+r.width);
  const clipped=await p.evaluate(()=>[...document.querySelectorAll('.controls button,#address')].filter(e=>e.getClientRects().length).filter(e=>{
    const r=e.getBoundingClientRect();return r.left<0||r.right>innerWidth+.5||r.top<43||r.bottom>108||!e.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2));
  }).map(e=>e.id));assert.deepEqual(clipped,[],'a toolbar action is covered or outside its 65px native band');
  const badges=['work-due-badge','checkpoint-return-chip','page-evidence-revisit','work-center-shortcut'];
  // DOM/tab order must remain unchanged, including when the toolbar wraps onto two rows.
  const visited=[];while(visited.length<24){await p.keyboard.press('Tab');const id=await p.evaluate(()=>document.activeElement.id);visited.push(id);if(id==='settings-button')break}
  assert.deepEqual(visited.filter(id=>badges.includes(id)),badges);
  for(const [i,id] of badges.entries()){
    const el=p.locator('#'+id);
    assert(await el.getAttribute('aria-label'));
    if(i%2===0)await el.click();else{await el.focus();await p.keyboard.press('Enter')}
    const panel=id==='page-evidence-revisit'?'page-evidence':'work-center';
    assert(await p.locator('#'+panel).isVisible());await p.evaluate(()=>openPanel(null));
  }
  assert(!(await p.evaluate(()=>sent)).some(x=>['navigate','new_tab','work_items_open'].includes(x.action)));
  assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);console.log('PASS '+lang+'/'+width+' address='+Math.floor(r.width)+'px, four actions via keyboard/pointer, preserved draft/focus, no clipping');await p.close();
 }
}finally{await b.close()}})().catch(e=>{console.error(e);process.exitCode=1});
