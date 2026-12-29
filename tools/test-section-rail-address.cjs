'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs'),{chromium}=require('playwright');
const read=f=>fs.readFileSync(f,'utf8');
const html=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',()=>read('ui/appearance.js'))
  .replace('/* HEADING_CONTROL_SCRIPT */ null',()=>read('ui/split-heading-control.js'))
  .replace('/* SECTION_RAIL_SCRIPT */ null',()=>read('ui/section-rail.js'));
// Run the trusted address shortcut entry point used by the native Ctrl+L / Alt+D / F6 action,
// not a Chromium chrome shortcut (which targets the outer test browser).
const shortcut=page=>page.evaluate(()=>{window.openPanel(null);window.focusAddress()});
const instruction=page=>page.evaluate(()=>sent.filter(m=>m.action==='heading_sync').map(m=>m.operation));
const selected=page=>page.evaluate(()=>{const e=document.activeElement;return [e.closest('[data-pane]')?.dataset.pane||e.id,e.value?.substring(e.selectionStart,e.selectionEnd)]});
(async()=>{const browser=await chromium.launch({executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE,headless:true});try{
 for(const lang of ['ru','en'])for(const width of [320,390,690]){
  const p=await browser.newPage({viewport:{width,height:172}}),errors=[],network=[];
  p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>network.push(r.url()));
  await p.setContent(html.replace('<html lang="ru">','<html lang="'+lang+'">'));
  await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};window.base={...state,private_mode:false,current_profile:'main',current_workspace:4,active:1,tabs:[{id:11,title:'A'},{id:22,title:'B'}],live_ids:[11,22],url:'https://b.invalid/b',
   split:{panes:[11,22],focus:'second',axis:'horizontal',percent:50,urls:['https://a.invalid/a','https://b.invalid/b']}}});
  let rev=9007199254740993n;
  const state=(rail,patch={},status='on')=>p.evaluate(({rail,revision,patch,status})=>window.browserUpdate({...base,...patch,heading_sync:{revision,status,rail}}),{rail,revision:String(rev),patch,status});
  await state(false);
  await shortcut(p);assert.deepEqual(await selected(p),['second','https://b.invalid/b']);assert.deepEqual(await instruction(p),[]);
  rev++;await state(true);await shortcut(p);
  const request={kind:'rail',revision:String(rev),enabled:false};
  assert.deepEqual(await instruction(p),[request],'address shortcut must explicitly ask host to close the rail');
  await shortcut(p);assert.deepEqual(await instruction(p),[request],'repeated shortcut must not send duplicate requests');
  assert(await p.locator('.split-addresses').isHidden(),'no optimistic disclosure');
  await state(true);assert(await p.locator('.split-addresses').isHidden());
  rev++;await state(false);assert.deepEqual(await selected(p),['second','https://b.invalid/b'],'accepted owner revision must select the active pane URL');await p.keyboard.type('test');
  assert.equal(await p.locator('[data-pane="second"] input').inputValue(),'test');
  for(const why of ['pair','pane','workspace','profile','split-exit','user-focus','focus-away-and-back','keyboard','panel','closed-window','gap','status']){
   rev++;await state(true);await shortcut(p);
   let patch={},status='on';
   if(why==='pair')patch.split={panes:[33,22],focus:'second',axis:'horizontal',percent:50,urls:['https://c.invalid/c','https://b.invalid/b']};
   if(why==='pane')patch.split={panes:[11,22],focus:'first',axis:'horizontal',percent:50,urls:['https://a.invalid/a','https://b.invalid/b']};
   if(why==='workspace')patch.current_workspace=5;if(why==='profile')patch.current_profile='other';
   if(why==='split-exit')patch.split=null;
   if(why==='user-focus'||why==='focus-away-and-back'){await p.locator('#split-exit').focus();if(why==='focus-away-and-back')await p.locator('#settings-button').focus()}
   if(why==='keyboard')await p.keyboard.press('Escape');
   if(why==='panel')await p.evaluate(()=>window.openPanel('tools'));
   if(why==='closed-window')await p.evaluate(()=>smartClosePrompt({scope:'window',window:'1',serial:'2',title:'Review',keep:'Keep',close:'Close',text:'Review tabs',blocked:false}));
   if(why==='gap')rev++;if(why==='status')status='changed';
   rev++;await state(false,patch,status);assert(!['first','second','address'].includes((await selected(p))[0]),why+' must not steal focus');
   if(why==='closed-window')await p.keyboard.press('Escape');
   await p.evaluate(()=>window.openPanel(null));
  }
  rev++;await state(false,{split:null});await shortcut(p);assert.deepEqual(await selected(p),['address','https://b.invalid/b']);
  assert.deepEqual(errors,[]);assert.deepEqual(network,[]);await p.close();
  console.log('PASS '+lang+'/'+width+': native address entry, whole selection, acknowledged close, no duplicate, stale pair/pane/scope/modal/input rejection');
 }
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1});
