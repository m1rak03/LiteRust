'use strict';
// Standalone real Chromium tests. The recorder substitutes for the native IPC
// boundary only; it cannot confirm profile persistence or Windows navigation.
const assert=require('node:assert/strict'), fs=require('node:fs');
const {chromium}=require('playwright');
const text=file=>fs.existsSync(file)?fs.readFileSync(file,'utf8'):' ';
const tab={url:'https://read.test/paper',title:'📖 Paper',address_shortened:false,scroll_position:[-10,389],group:0,observed_at:100};
const reduced={url:'https://short.test/result',title:'short.test',address_shortened:true,scroll_position:null,group:null,observed_at:null};
const row={id:12,why:'Compare <img src=x onerror=alert(1)>',notes:'  Мои\n notes ',saved_at:95,active:1,
  split:{panes:[0,1],percent:54,axis:'horizontal',focus:'second'},groups:[{title:'Reading',color:'teal',pinned:true,collapsed:false}],tabs:[tab,reduced]};
const blank={entries:[],private_mode:false,now:120,context_key:'space-a',preview_key:'preview-a1',active_tabs:[
  {url:tab.url,title:tab.title,scroll_available:true,address_shortened:false},
  {url:reduced.url,title:reduced.title,scroll_available:false,address_shortened:true}
]};
(async()=>{
const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||process.env.LITERUST_CHROMIUM||undefined});
try {
 const p=await browser.newPage({viewport:{width:760,height:800}}),errors=[],requests=[];
 p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>requests.push(r.url()));
 await p.setContent('<meta charset=utf-8><meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'"><main><section id="host"></section><section id="other"></section></main>');
 await p.addScriptTag({content:text('ui/task-checkpoint.js')});await p.addStyleTag({content:text('ui/task-checkpoint.css')});
 assert.equal(await p.evaluate(()=>typeof window.LiteRustTaskCheckpoint?.mount),'function','task checkpoint component entry point');
 await p.evaluate(()=>{window.log=[];window.openPanel=(lang='en')=>{
   window.panel?.destroy();window.panel=window.LiteRustTaskCheckpoint.mount(document.querySelector('#host'),{language:lang,send:(action,payload)=>window.log.push({action,payload})});
 };window.openPanel()});
 const root=p.locator('#host'),update=s=>p.evaluate(v=>window.panel.update(v),s),ack=s=>p.evaluate(v=>window.panel.ack(v),s),log=()=>p.evaluate(()=>window.log);
 const btn=name=>root.getByRole('button',{name,exact:true});
 const why=root.getByRole('textbox',{name:'Reason to return'}),notes=root.getByRole('textbox',{name:'Task notes'});
 let n=0;const passed=s=>console.log('PASS',++n,s);
 await update(blank);assert(await btn('Save checkpoint').isDisabled());
 await why.fill('Return for the conclusions');await notes.fill('Keep paragraph 2');
 await btn('Save checkpoint').focus();await p.keyboard.press('Enter');
 let l=await log();assert.equal(l.length,1);const req=l[0].payload.request;assert(Number.isSafeInteger(req)&&req>0);
 assert.deepEqual(l[0],{action:'checkpoint_mutate',payload:{request:req,context_key:'space-a',preview_key:'preview-a1',mutation:{op:'save',why:'Return for the conclusions',notes:'Keep paragraph 2'}}});
 assert(await btn('Save checkpoint').isDisabled());assert.match(await root.getByRole('status').innerText(),/Waiting/i);
 await ack({request:req+100,ok:true});assert.equal(await notes.inputValue(),'Keep paragraph 2');assert(await btn('Save checkpoint').isDisabled());
 await update(blank);assert.equal(await why.inputValue(),'Return for the conclusions');
 await ack({request:req,ok:false,error:'limit'});assert.match(await root.getByRole('status').innerText(),/not saved|not applied/i);
 assert.equal(await notes.inputValue(),'Keep paragraph 2');assert(await btn('Save checkpoint').isEnabled());passed('real keyboard save; exact payload, refused/stale ACKs do not clear a draft or claim success');
 await btn('Save checkpoint').click();l=await log();const req2=l.at(-1).payload.request;
 await notes.fill('a later edit');await ack({request:req2,ok:true});assert.equal(await notes.inputValue(),'a later edit');
 assert.equal(await root.locator('[data-checkpoint-id]').count(),0);await update({...blank,entries:[row]});
 await btn('Details').focus();await p.keyboard.press('Enter');assert.equal(await btn('Details').getAttribute('aria-expanded'),'true');
 assert.match(await root.innerText(),/Position unknown/);assert.match(await root.innerText(),/Observed 20 s ago/);
 assert.match(await root.innerText(),/No observation/);assert.match(await root.innerText(),/54%/);assert.match(await root.innerText(),/Reading/);
 assert.match(await root.innerText(),/Compare <img src=x onerror=alert\(1\)>/);assert.equal(await root.locator('img,iframe,a').count(),0);passed('saved layout and observations are explicit; unknown/shortened fields are labelled, hostile title stays text');
 const seen=await log();await btn('Restore separately').click();assert.deepEqual(await log(),seen);
 await btn('Cancel').click();assert.deepEqual(await log(),seen);
 await btn('Restore separately').click();await btn('Confirm restore').focus();await p.keyboard.press('Enter');
 assert.deepEqual((await log()).at(-1),{action:'checkpoint_restore',payload:{id:12,context_key:'space-a'}});
 assert.equal(await btn('Confirm restore').count(),0);
 // Separate restoration deliberately detaches into ordinary workspace 0.
 // Never promise a contextual return card across workspaces or for legacy rows.
 const disclosure=()=>root.locator('.ck-confirm').innerText();
 const checkpointRestore=async (entry, pattern, absent=null)=>{
   await update({...blank,entries:[{...entry}]});
   const before=await log();await btn('Restore separately').click();
   assert.match(await disclosure(),pattern);
   if(absent)assert.doesNotMatch(await disclosure(),absent);
   assert.deepEqual(await log(),before);
   await btn('Cancel').click();assert.deepEqual(await log(),before);
 };
 await checkpointRestore(row,/older checkpoint has no recorded workspace/i,/open this page with task context/i);
 await checkpointRestore({...row,workspace:0},/task context is shown only on eligible pages/i,/ordinary workspace|older checkpoint/i);
 const named={...row,workspace:4};
 await checkpointRestore(named,/new window opens in the ordinary workspace.*reason and notes stay in their original workspace/is);
 await btn('Restore separately').click();
 assert.match(await disclosure(),/open this page with task context/i);
 await btn('Cancel').click();
 await btn('Open this page with task context').click();
 assert.deepEqual((await log()).at(-1),{action:'checkpoint_return_tab',payload:{id:12,tab_index:0,context_key:'space-a'}});
 await btn('Restore separately').click();await btn('Confirm restore').click();
 assert.deepEqual((await log()).at(-1),{action:'checkpoint_restore',payload:{id:12,context_key:'space-a'}});
 await checkpointRestore({...named,tabs:[reduced],active:0,split:null,groups:[]},/reason and notes stay in their original workspace/i,/open this page with task context/i);
 await checkpointRestore({...row,workspace:0,tabs:[reduced],active:0,split:null,groups:[]},/no saved page is eligible for task context/i,/open this page with task context/i);
 await update({...blank,entries:[row]});
 passed('restore confirmation distinguishes named, ordinary and legacy contexts; same-workspace return remains explicit and no ordinary restore carries notes');
 const observe=btn('Record current observation');assert.equal(await observe.count(),1);await observe.click();
 assert.deepEqual((await log()).at(-1),{action:'checkpoint_observe',payload:{id:12,tab_index:0,context_key:'space-a'}});passed('opening details/cancel never navigates; explicit restore and observation send exact native intents only');
 await btn('Delete').click();await btn('Confirm delete').click();const rm=(await log()).at(-1);assert.deepEqual(rm.payload,{request:rm.payload.request,mutation:{op:'remove',id:12},context_key:'space-a'});
 assert.equal(await root.locator('[data-checkpoint-id]').count(),1);await ack({request:rm.payload.request,ok:false});
 assert.equal(await root.locator('[data-checkpoint-id]').count(),1);
 await update({...blank,entries:[row],now:80});assert.match(await root.innerText(),/Observation age unknown/);
 await btn('Restore separately').click();await update({...blank,entries:[]});assert.equal(await btn('Confirm restore').count(),0);
 await update({...blank,context_key:'other',entries:[row]});assert.equal(await why.inputValue(),'');
 await why.fill('sensitive draft');await notes.fill('private note');await btn('Save checkpoint').click();const stale=(await log()).at(-1).payload.request;
 await update({...blank,private_mode:true,entries:[row]});assert.equal(await root.getByRole('textbox').count(),0);assert.doesNotMatch(await root.innerText(),/Compare|sensitive draft|📖 Paper|read.test|private note/);
 await ack({request:stale,ok:true});await update(blank);assert.equal(await why.inputValue(),'');assert.equal(await notes.inputValue(),'');passed('deletion is durable-ACK only; clock rollback, lost targets and private/context changes fail closed');
 await why.fill('keep my draft');
 for(const bad of ['https://private.test/?ticket=SECRET','https://user:SECRET@private.test/','literust://passwords','data:text/plain,SECRET','https://private.test/#SECRET']){
   await update({...blank,active_tabs:[{url:bad,title:'SECRET',scroll_available:true,address_shortened:false}]});
   assert.doesNotMatch(await root.textContent(),/SECRET|literust:\/\/passwords/);
   assert(await btn('Save checkpoint').isDisabled());assert.equal(await why.inputValue(),'keep my draft');
 }
 await update({...blank,active_tabs:[{...blank.active_tabs[1],title:'SECRET'}]});
 assert.doesNotMatch(await root.textContent(),/SECRET/);assert(await btn('Save checkpoint').isEnabled());
 passed('unexpected credentialed, raw query/fragment or internal preview fails closed; shortened title never leaks original data');
 const previous=await log();
 await update({...blank,preview_key:''});assert(await btn('Save checkpoint').isDisabled());
 await update({...blank,context_key:''});assert.equal(await root.getByRole('textbox').count(),0);
 await update({...blank,context_key:'next-space',preview_key:'rev-17'});await why.fill('new task');
 await p.evaluate(()=>{window.staleForm=document.querySelector('#host form')});
 await update({...blank,context_key:'next-space-2',preview_key:'rev-18'});await why.fill('different task');
 await p.evaluate(()=>window.staleForm.dispatchEvent(new Event('submit',{cancelable:true})));
 assert.deepEqual(await log(),previous);
 await btn('Save checkpoint').click();const newReq=(await log()).at(-1);
 assert.deepEqual([newReq.payload.context_key,newReq.payload.preview_key],['next-space-2','rev-18']);
 await update({...blank,context_key:'next-space-2',preview_key:'rev-19'});await ack({request:newReq.payload.request,ok:false});
 assert.equal(await why.inputValue(),'different task');
 passed('exact host context/preview keys on intents; missing keys disable access; detached form cannot save another context');
 await p.setViewportSize({width:320,height:640});await p.evaluate(()=>window.openPanel('ru'));
 await update({...blank,entries:[{...row,why:'Я'.repeat(390),notes:'Многострочно\n'.repeat(80)}]});
 await btn('Подробнее').click();assert(await root.getByRole('textbox',{name:'Зачем вернуться'}).isVisible());
 assert.match(await root.innerText(),/Позиция неизвестна/);assert.match(await root.innerText(),/Наблюдений нет/);
 assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
 await p.evaluate(()=>document.body.style.zoom='1.5');assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
 await update({...blank,entries:[{...row,workspace:4}]});
 await btn('Открыть отдельно').click();
 assert.match(await disclosure(),/причина и заметки останутся в исходном пространстве/i);
 assert.match(await disclosure(),/Открыть эту страницу с заметками задачи/i);
 assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
 await btn('Отмена').click();await btn('Подробнее').focus();
 assert(await btn('Подробнее').evaluate(e=>e.matches(':focus')));await update({...blank,entries:[row]});
 assert(await btn('Подробнее').evaluate(e=>e.matches(':focus')));passed('Russian 320px layout at 150% fits; keyboard focus survives routine state refresh');
 await p.evaluate(()=>{window.panel.destroy();window.panel.update({private_mode:false,entries:[]});window.panel.ack({request:1,ok:true})});
 assert.equal(await root.locator('*').count(),0);assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);passed('destruction is inert, no document navigation or network, no uncaught browser errors');
}finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
