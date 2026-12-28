'use strict';
// Actual toolbar in Chromium; only the native IPC/model/receipt is a test double.
const assert=require('node:assert/strict'),fs=require('node:fs'),{chromium}=require('playwright');
const read=p=>fs.existsSync(p)?fs.readFileSync(p,'utf8'):'';
const raw=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',()=>read('ui/appearance.js'))
  .replace('/* CHECKPOINT_SCRIPT */',()=>read('ui/task-checkpoint.js'))
  .replace('/* PAGE_EVIDENCE_SCRIPT */',()=>read('ui/page-evidence-panel.js'))
  .replace('/* WORK_REMINDERS_SCRIPT */',()=>read('ui/work-reminders.js'))
;
const html=raw.replace('/* PENCIL_TOOLBAR_CSS */',()=>read('ui/pencil-toolbar.css'))
  .replace('/* PENCIL_TOOLBAR_SCRIPT */',()=>read('ui/pencil-toolbar.js'));
const ready={available:true,owner:'w1:s0:t8:v2:n7',epoch:1,revision:1,mode:'idle',dirty:false,can_undo:false,can_save:false};
async function run(){
 const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
 try{
  console.log('Chromium',browser.version());
  // Missing module remains a fail-closed fallback; the shipping host now embeds it.
  const inactive=await browser.newPage();
  try{
    await inactive.setContent(raw);
    await inactive.evaluate(m=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};browserUpdate({...state,pencil_toolbar:m});},ready);
    assert(await inactive.locator('#pencil-ui').isHidden());assert(await inactive.locator('#pencil-ui').evaluate(e=>e.inert));
    await inactive.locator('#pencil-toggle').evaluate(e=>e.click());
    assert.equal(await inactive.evaluate(()=>sent.filter(x=>x.action==='pencil_command').length),0);
    console.log('PASS missing module fallback remains hidden and inert even with mock model');
  }finally{await inactive.close();}
  const disabled=await browser.newPage();
  try{
    await disabled.setContent(html);
    await disabled.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
      window.normal={...state,private_mode:false,tabs:[{id:8,title:'Current'}],active:0,live_ids:[8],url:'https://local.invalid/guide',current_workspace:0};
      browserUpdate({...normal,pencil_toolbar:null});
    });
    assert(await disabled.locator('#pencil-ui').isHidden());assert(await disabled.locator('#pencil-ui').evaluate(e=>e.inert));
    await disabled.evaluate(()=>browserUpdate({...normal,pencil_toolbar:{available:false}}));
    await disabled.locator('#pencil-toggle').evaluate(e=>e.click());
    assert.equal(await disabled.evaluate(()=>sent.filter(x=>x.action==='pencil_command').length),0);
    assert(await disabled.locator('#pencil-ui').isHidden());assert(await disabled.locator('#pencil-ui').evaluate(e=>e.inert));
    console.log('PASS embedded shipping module remains hidden and inert without native authority');
  }finally{await disabled.close();}
  // Actual browserUpdate order: revocation and active-tab changes can
  // arrive in the same trusted model update, before the tab strip is rebuilt.
  // Never leave keyboard focus on the previous (possibly removed/hidden) tab.
  for(const lang of ['en','ru']){
   const p=await browser.newPage({viewport:{width:900,height:650},reducedMotion:'reduce'});
   try{
    await p.setContent(html.replace('<html lang="ru">','<html lang="'+lang+'">'));
    await p.evaluate(m=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
      window.base={...state,private_mode:false,tabs:[{id:8,title:'A'},{id:9,title:'B'}],active:0,live_ids:[8,9],url:'https://local.invalid/a',current_workspace:0};
      browserUpdate({...base,pencil_toolbar:m});
    },ready);
    await p.locator('#pencil-toggle').click();await p.locator('#pencil-begin').focus();
    await p.evaluate(()=>browserUpdate({...base,active:1,url:'https://local.invalid/b',pencil_toolbar:null}));
    await p.locator('#pencil-ui').evaluate(e=>{if(!e.hidden||!e.inert)throw Error('revocation must hide and retire');});
    assert.equal(await p.evaluate(()=>document.activeElement.id),'tab-body-9','same-turn revocation must focus the new active body');
    assert.equal(await p.evaluate(()=>sent.filter(m=>m.action==='pencil_command'||m.action==='select_tab'||m.action==='close_tab').length),0,'restoring focus alone must send no tab/pencil mutation');
    // A removed active tab is a second case; the next selected body is only
    // created by the new render, so guessing from old DOM also cannot work.
    await p.evaluate(m=>browserUpdate({...base,active:1,url:'https://local.invalid/b',pencil_toolbar:{...m,epoch:2,owner:'new'}}),ready);
    await p.locator('#pencil-toggle').click();await p.locator('#pencil-begin').focus();
    await p.evaluate(()=>browserUpdate({...base,tabs:[{id:10,title:'New'}],active:0,live_ids:[10],url:'https://local.invalid/c',pencil_toolbar:null}));
    assert.equal(await p.evaluate(()=>document.activeElement.id),'tab-body-10','same-turn replacement must focus the newly created selected body');
    assert(await p.locator('#pencil-ui').isHidden());assert(await p.locator('#pencil-ui').evaluate(e=>e.inert));
    assert.equal(await p.evaluate(()=>sent.filter(m=>m.action==='pencil_command'||m.action==='select_tab'||m.action==='close_tab').length),0);
    // A synchronous render defect must not leave an old actionable model.
    // The exception must still propagate; finally is not an error suppressor.
    await p.evaluate(m=>browserUpdate({...state,pencil_toolbar:{...m,epoch:3,owner:'third'}}),ready);
    await p.locator('#pencil-toggle').click();await p.locator('#pencil-begin').focus();
    const propagated=await p.evaluate(()=>{
      const appearance=window.applyAppearance;
      window.applyAppearance=()=>{throw Error('fixture render failure')};
      try{browserUpdate({...state,private_mode:true,pencil_toolbar:null});return false;}
      catch(e){return e.message==='fixture render failure';}
      finally{window.applyAppearance=appearance;}
    });
    assert(propagated,'render failure must be propagated');
    assert(await p.locator('#pencil-ui').isHidden());assert(await p.locator('#pencil-ui').evaluate(e=>e.inert));
    assert.equal(await p.evaluate(()=>sent.filter(m=>m.action==='pencil_command'||m.action==='select_tab'||m.action==='close_tab').length),0);
    console.log('PASS '+lang+' same-turn tab switch/replacement, render-failure revocation and focus without input');
   }finally{await p.close();}
  }
  for(const lang of ['en','ru'])for(const width of [320,390,690,900,1120]){
   const p=await browser.newPage({viewport:{width,height:650},reducedMotion:'reduce'}),errors=[],requests=[];
   p.on('pageerror',e=>errors.push(String(e)));p.on('request',r=>requests.push(r.url()));
   try{
    await p.setContent(html.replace('<html lang="ru">','<html lang="'+lang+'">'));
    await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};window.base={...state,private_mode:false,tabs:[{id:8,title:'Current'}],live_ids:[8],url:'https://local.invalid/guide',active:0,current_workspace:0,site_host:'local.invalid',network_blocking:true,
      goal_summary:{title:'Plan a long trip with other people',checked:19,total:21,linked:2,marked:true},
      checkpoint_return:{key:'w:2',why:'Return',notes:'',observed_at:15,refreshable:true}};
      browserUpdate(base);pageEvidenceUpdate({private_mode:false,supported:true,can_capture:true,scope:'w:1',revisit_badge:'missing',entries:[]});
      workReminderUpdate({available:true,count:128,ticket:11,quiet:false});
    });
    const el=id=>p.locator('#'+id),toggle=el('pencil-toggle'),strip=el('pencil-strip'),address=el('address'),status=el('pencil-announcement');
    const update=(m,basePatch={})=>p.evaluate(([m,b])=>browserUpdate({...base,...b,pencil_toolbar:m}),[m,basePatch]);
    const ack=a=>p.evaluate(a=>window.pencilToolbarAck(a),a);
    const sent=()=>p.evaluate(()=>window.sent.filter(m=>m.action==='pencil_command'));
    const command=async name=>{
      const before=(await sent()).length;await el('pencil-'+name).click();const messages=await sent();assert.equal(messages.length,before+1);
      const m=messages.at(-1);assert.equal(m.command,name);assert(Number.isSafeInteger(m.request));
      return m;
    };
    const checkLayout=async()=>{
      const boxes=await p.evaluate(()=>Array.from(document.querySelectorAll('.controls button,#address,#pencil-ui button,.window-controls button'))
        .filter(e=>e.getClientRects().length).filter(e=>{const r=e.getBoundingClientRect(),top=e.closest('.tabstrip')?0:43,bottom=top===0?43:108;
          return r.left<-.5||r.right>innerWidth+.5||r.top<top-.5||r.bottom>bottom+.5||!e.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))}).map(e=>e.id));
      assert.deepEqual(boxes,[],'visible buttons must fit and be hittable within existing toolbar bands');
      const r=await address.boundingBox();assert(r.width>=(width===320?90:width===390?96:128),'address remains usable: '+r.width);
    };
    assert.equal(await toggle.count(),1,'exact toolbar needs a pencil entry');
    assert(await toggle.isHidden());assert(await strip.isHidden());assert(await el('pencil-ui').evaluate(e=>e.inert));
    await address.fill('unsent address draft');await update(ready);
    assert(await toggle.isVisible());assert(await strip.isHidden());assert.equal(await address.inputValue(),'unsent address draft');
    assert.equal(await p.evaluate(()=>document.activeElement.id),'address');
    await checkLayout();
    await toggle.focus();await p.keyboard.press('Enter');assert(await strip.isVisible());assert(await el('pencil-begin').evaluate(e=>e===document.activeElement));
    assert.equal((await sent()).length,0);await checkLayout();
    await el('pencil-begin').evaluate(e=>e.click());assert.equal((await sent()).length,0,'synthetic click cannot activate');
    const begin=await command('begin');
    assert.deepEqual(begin,{action:'pencil_command',command:'begin',request:1,owner:ready.owner,epoch:1,revision:1});
    for(const diff of [{request:begin.request+1},{owner:'other'},{epoch:2},{revision:2}]){
      await ack({...begin,...diff,ok:true,model:{...ready,revision:2,mode:'drawing'}});
      assert(await el('pencil-begin').isDisabled());assert(await el('pencil-done').isHidden());
    }
    const drawing={...ready,revision:2,mode:'drawing'};
    await ack({...begin,ok:true,model:drawing});assert(await el('pencil-done').isEnabled());
    const dirty={...drawing,revision:3,dirty:true,can_undo:true};await update(dirty);await checkLayout();
    assert.match(await status.textContent(),lang==='en'?/unsaved/i:/не сохран/i);
    await update(drawing);assert(await el('pencil-undo').isEnabled(),'stale update cannot erase dirty work');
    const undo=await command('undo');assert.equal(undo.revision,3);
    await ack({...begin,ok:true,model:drawing});assert(await el('pencil-undo').isDisabled(),'duplicate old receipt cannot unlock another request');
    await ack({...undo,ok:false});assert(await el('pencil-undo').isEnabled());
    assert.match(await status.textContent(),lang==='en'?/not applied/i:/не примен/i);
    const done=await command('done'),review={...dirty,revision:4,mode:'review',can_save:true};
    await ack({...done,ok:true,model:review});assert(await el('pencil-save').isEnabled());assert(await el('pencil-done').isHidden());
    let saveCount=(await sent()).length;await el('pencil-save').focus();await p.keyboard.press('Enter');
    let save=(await sent()).at(-1);assert.equal((await sent()).length,saveCount+1);assert.equal(save.command,'save');assert.equal(save.revision,4);
    await ack({...save,ok:false});assert(await el('pencil-save').isEnabled(),'rejected save leaves explicit retry in caller hands');
    save=await command('save');assert.equal(save.revision,4);
    assert.doesNotMatch(await status.textContent(),lang==='en'?/^Saved$/i:/^Сохранено$/i);
    await ack({...save,ok:true,model:{...review,revision:5}});assert(await el('pencil-save').isDisabled(),'receipt cannot claim save while still dirty');
    const clean={...review,revision:5,dirty:false,can_save:false};
    await ack({...save,ok:true,model:clean});assert.match(await status.textContent(),lang==='en'?/saved/i:/сохранено/i);
    await update({...review,revision:6});
    let n=(await sent()).length;await el('pencil-dismiss').click();assert.equal((await sent()).length,n);assert(await el('pencil-confirm-discard').isVisible());await checkLayout();
    await p.keyboard.press('Escape');assert.equal((await sent()).length,n);assert(await strip.isVisible());assert(await el('pencil-confirm-discard').isHidden());
    await el('pencil-dismiss').click();await update({...review,revision:7});
    assert(await el('pencil-confirm-discard').isHidden(),'changed drawing revision requires new discard consent');
    await el('pencil-dismiss').click();await el('pencil-confirm-discard').click();
    const dismiss=(await sent()).at(-1);assert.equal((await sent()).length,n+1);assert.equal(dismiss.command,'dismiss');assert.equal(dismiss.revision,7);
    await ack({...dismiss,ok:true,model:{...ready,revision:8}});assert(await strip.isHidden());
    assert(await toggle.isVisible());await address.fill('second unsent draft');
    await update({...ready,revision:8});assert.equal(await address.inputValue(),'second unsent draft');
    await update(null);assert(await toggle.isHidden());await ack({...dismiss,ok:true,model:{...ready,revision:9}});await update({...ready,revision:9});
    assert(await toggle.isHidden(),'revoked epoch cannot resurrect from stale receipt or model');
    await update({...ready,epoch:2,owner:'next'});assert(await toggle.isVisible());
    await update({...ready,epoch:2,owner:'next'},{});assert(await toggle.isVisible());
    await toggle.click();await p.keyboard.press('Escape');assert(await strip.isHidden());assert(await toggle.evaluate(e=>e===document.activeElement));
    assert.equal((await sent()).length,n+1);
    await update({...ready,epoch:2,owner:'next'},{private_mode:true});assert(await toggle.isHidden());
    await update({...ready,epoch:3,owner:'third'});assert(await toggle.isVisible());
    await update({...ready,epoch:3,owner:'third'},{active:0,url:'https://local.invalid/changed'});
    assert(await toggle.isHidden(),'old exact owner cannot follow a changed document');
    await update({...ready,epoch:4,owner:'split-no'},{tabs:[{id:8,title:'Current'},{id:9,title:'Other'}],split:{panes:[8,9],focus:'first',axis:'horizontal',percent:50,urls:['https://local.invalid/guide','https://local.invalid/other']}});
    assert(await toggle.isHidden());assert.equal((await sent()).length,n+1);
    await update({...ready,epoch:5,owner:'bad<iframe'});assert(await toggle.isHidden());
    await update({...ready,epoch:6,owner:'bad-mode',mode:'idle',dirty:true});assert(await toggle.isHidden());
    await update({...ready,epoch:7,owner:'fresh'});assert(await toggle.isVisible());
    await toggle.click();const stale=await command('begin');await update({...ready,epoch:8,owner:'new-controller'});
    await ack({...stale,ok:true,model:{...ready,epoch:7,owner:'fresh',revision:2,mode:'drawing'}});
    assert(await strip.isHidden());await toggle.click();assert(await el('pencil-begin').isEnabled());assert(await el('pencil-done').isHidden());
    await el('pencil-begin').focus();
    await update(null);
    assert(await toggle.isHidden());
    assert(await el('tab-body-8').evaluate(e=>e===document.activeElement),'revocation returns focus to the active tab body, not its shell or Close');
    assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);
    console.log('PASS '+lang+'/'+width+' owner/revision/receipt, explicit save/discard, native band/address/badges, private/document/Split guards');
   }finally{await p.close();}
  }
 }finally{await browser.close();}
}
if(require.main===module)run().catch(e=>{console.error(e);process.exitCode=1});
