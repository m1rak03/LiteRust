'use strict';
// Real Chromium component tests; fixture callbacks record host commands.
// Native authorization, profile transactions and opening URLs are tested separately.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const read=path=>fs.readFileSync(path,'utf8');
const entries=[
  {id:1,revision:2,done:false,data:{kind:'task',title:'<img src=x onerror=alert(1)> Цель',checklist:[{text:'Купить детали',checked:false}]}},
  {id:2,revision:1,done:false,data:{kind:'deferred',title:'Later',url:'https://example.invalid/later',context:'Workshop',due_at:100}},
  {id:3,revision:1,done:false,data:{kind:'decision',title:'Bike',rows:[{option:'City',criterion:'Weight',value:'12 kg',source_url:'https://example.invalid/source'}]}},
  {id:4,revision:1,done:false,data:{kind:'reading',title:'Short article',url:'https://example.invalid/short',minutes:15}},
  {id:5,revision:1,done:false,data:{kind:'reading',title:'Long article',url:'https://example.invalid/long',minutes:45}},
  {id:6,revision:1,done:false,data:{kind:'reading',title:'Unknown article',url:'https://example.invalid/unknown',minutes:null}},
  {id:7,revision:1,done:true,data:{kind:'task',title:'Completed task',checklist:[]}}
];
const state={items:entries,now:120,private_mode:false,active_url:'https://example.invalid/current',active_title:'Current tab',active_address_shortened:false};
async function pageFixture(browser,language='en',width=760){
  const p=await browser.newPage({viewport:{width,height:720}});
  p.setDefaultTimeout(5000);
  const errors=[],requests=[];p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>requests.push(r.url()));
  await p.setContent('<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'; form-action \'none\'"><style>body{margin:8px;font:14px system-ui}#root{max-width:900px;}</style></head><body><section id="root"></section></body></html>');
  await p.addStyleTag({content:read('ui/work-items.css')});
  await p.addScriptTag({content:read('ui/work-items.js')});
  await p.evaluate(({state,language})=>{
    window.messages=[];window.fixture=state;
    window.component=LiteRustWorkItems.mount(document.querySelector('#root'),{language,send:(action,payload)=>messages.push({action,payload})});
    component.update(fixture);
  },{state,language});
  return {p,errors,requests};
}
const button=(p,name)=>p.getByRole('button',{name,exact:true});
const record=(p,id)=>p.locator('[data-work-id="'+id+'"]');
const calls=p=>p.evaluate(()=>messages);
const last=p=>p.evaluate(()=>messages.at(-1));
const update=(p,patch)=>p.evaluate(patch=>{fixture={...fixture,...patch};component.update(fixture)},patch);
const ack=(p,result)=>p.evaluate(result=>component.ack(result),result);
const form=p=>p.getByRole('form');
async function test(browser,name,fn,language='en',width=760){
 const {p,errors,requests}=await pageFixture(browser,language,width);
 try{await fn(p);assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);console.log('PASS '+name);}
 finally{await p.close();}
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||process.env.LITERUST_CHROMIUM||undefined});
 let failures=0;
 const run=async(...args)=>{try{await test(browser,...args)}catch(e){failures++;console.error('FAIL '+args[0],e);}};
 try{
 await run('unfinished literal text and safe search',async p=>{
   assert.equal(await record(p,1).locator('img').count(),0);
   assert(await record(p,1).getByText('<img src=x onerror=alert(1)> Цель',{exact:true}).isVisible());
   assert.equal(await record(p,7).count(),0);
   await p.getByRole('searchbox',{name:'Search work items'}).fill('КУПИТЬ');
   assert(await record(p,1).isVisible());assert.equal(await record(p,2).count(),0);
   await p.getByRole('searchbox').fill('.*');assert(await p.getByText('No matching items.',{exact:true}).isVisible());
   assert.deepEqual(await calls(p),[]);
 });
 await run('task creation with exact checkbox data, refusal and stale ack',async p=>{
   await button(p,'New task').click();
   await form(p).getByLabel('Title').fill('Plan');
   await button(p,'Add checklist step').click();
   await form(p).getByLabel('Step 1',{exact:true}).fill('Step <b>1</b>');
   await form(p).getByLabel('Step 1 completed').check();
   await form(p).getByRole('button',{name:'Save',exact:true}).press('Enter');
   const first=await last(p);
   assert.deepEqual(first,{action:'work_items_mutate',payload:{request:first.payload.request,mutation:{op:'create',data:{kind:'task',title:'Plan',checklist:[{text:'Step <b>1</b>',checked:true}]}}}});
   assert(await form(p).getByRole('button',{name:'Save',exact:true}).isDisabled());
   assert(await form(p).getByLabel('Title').isDisabled());
   await ack(p,{request:first.payload.request+100,ok:true});assert(await form(p).isVisible());
   await ack(p,{request:first.payload.request,ok:false,error:'bad <img>'});
   assert(await button(p,'Save').evaluate(e=>e===document.activeElement),'Keyboard focus returns after refusal');
   assert(await form(p).getByLabel('Title').isEnabled());assert.equal(await form(p).getByLabel('Step 1',{exact:true}).inputValue(),'Step <b>1</b>');
   await button(p,'Save').click();
   const second=await last(p);assert(second.payload.request>first.payload.request);
   // A late refusal from the earlier attempt is not allowed to unlock this submit.
   await ack(p,{request:first.payload.request,ok:false});assert(await button(p,'Save').isDisabled());
   await ack(p,{request:second.payload.request,ok:true});assert.equal(await form(p).count(),0);
   assert.equal(await p.getByText('Plan',{exact:true}).count(),0,'No optimistic insert before authoritative update');
   await update(p,{items:[...entries,{id:8,revision:1,done:false,data:second.payload.mutation.data}]});assert(await record(p,8).isVisible());
 });
 await run('editing keeps revision and draft across host refresh',async p=>{
   await record(p,1).getByRole('button',{name:'Edit',exact:true}).click();
   await form(p).getByLabel('Title').fill('My draft');
   await update(p,{items:entries.map(x=>x.id===1?{...x,revision:3,data:{...x.data,title:'Concurrent edit'}}:x)});
   assert.equal(await form(p).getByLabel('Title').inputValue(),'My draft');
   await button(p,'Save').click();const m=await last(p);
   assert.equal(m.payload.mutation.op,'replace');assert.equal(m.payload.mutation.id,1);assert.equal(m.payload.mutation.revision,2);
   await ack(p,{request:m.payload.request,ok:false,error:'stale'});assert.equal(await form(p).getByLabel('Title').inputValue(),'My draft');
   await button(p,'Cancel').click();assert(await record(p,1).getByText('Concurrent edit',{exact:true}).isVisible());
 });
 await run('deferred due state read-only; explicit current page + open',async p=>{
   await button(p,'Deferred').click();
   assert(await record(p,2).getByText('Due',{exact:true}).isVisible());
   await update(p,{now:90});assert.equal(await record(p,2).getByText('Due',{exact:true}).count(),0);assert.deepEqual(await calls(p),[]);
   await button(p,'New deferred item').click();assert.equal(await form(p).getByLabel('URL',{exact:true}).inputValue(),'');
   await form(p).getByRole('button',{name:'Use current page',exact:true}).click();
   assert.equal(await form(p).getByLabel('URL',{exact:true}).inputValue(),state.active_url);
   await form(p).getByLabel('Context').fill('After lunch');
   await button(p,'Save').click();const m=await last(p);assert.deepEqual(m.payload.mutation.data,{kind:'deferred',title:'Current tab',url:state.active_url,context:'After lunch',due_at:null});
   await ack(p,{request:m.payload.request,ok:true});
   await record(p,2).getByRole('button',{name:'Open page',exact:true}).click();
   assert.deepEqual(await last(p),{action:'work_items_open',payload:{id:2,revision:1}});
 });
 await run('shortened current address is disclosed before use; saving and opening stay separate',async p=>{
   await update(p,{active_tabs:null,preview_key:null,active_url:'https://watch.invalid/video',active_title:'watch.invalid',active_address_shortened:true});
   await button(p,'New reading item').click();
   const url=form(p).getByLabel('URL',{exact:true});
   assert.equal(await url.inputValue(),'');
   assert.equal(await button(p,'Use current page').count(),0,'a shortened address is not the current page');
   assert(await form(p).getByText(/may open a different page/i).isVisible());
   assert(await form(p).getByText('https://watch.invalid/video',{exact:true}).isVisible());
   await button(p,'Use shortened address').click();
   assert.equal(await url.inputValue(),'https://watch.invalid/video');
   assert.deepEqual(await calls(p),[],'using the displayed address edits only the draft');
   await button(p,'Save').click();
   const all=await calls(p);assert.equal(all.length,1);assert.equal(all[0].action,'work_items_mutate');
   assert.deepEqual(all[0].payload.mutation.data,{kind:'reading',url:'https://watch.invalid/video',title:'watch.invalid',minutes:null});
 });
 await run('manually supplied deep link requires explicit review of that exact address',async p=>{
   await button(p,'New deferred item').click();
   await form(p).getByLabel('Title').fill('Вернуться');await form(p).getByLabel('Context').fill('Позже');
   const url=form(p).getByLabel('URL',{exact:true});
   await url.fill('https://example.invalid/watch?v=7#part-2');await button(p,'Save').click();
   assert.deepEqual(await calls(p),[],'manual query/fragment is not silently saved');
   const reviewed=form(p).getByRole('checkbox');await reviewed.check();
   await url.fill('https://example.invalid/watch?v=8#part-2');
   assert(!(await reviewed.isChecked()),'approval does not follow edits');
   await button(p,'Save').click();assert.deepEqual(await calls(p),[]);
   await reviewed.check();await button(p,'Save').click();
   const all=await calls(p);assert.equal(all.length,1);assert.equal(all[0].action,'work_items_mutate');
   assert.equal(all[0].payload.mutation.data.url,'https://example.invalid/watch?v=8#part-2');
 });
 await run('Russian shortened source and invalid or private replacement',async p=>{
   await update(p,{active_url:'https://site.invalid/book',active_title:'site.invalid',active_address_shortened:true});
   await button(p,'Отложить страницу').click();
   assert(await form(p).getByText(/другую страницу/i).isVisible());
   const shortened=button(p,'Использовать сокращённый адрес');assert(await shortened.isEnabled());
   await update(p,{active_url:'https://site.invalid/book?token=fixture',active_address_shortened:false});
   assert(await form(p).getByLabel('URL',{exact:true}).inputValue()==='');
   assert(await button(p,'Текущая страница').isDisabled(),'unredacted host values never become suggestions');
   assert(!(await form(p).innerText()).includes('token=fixture'));
   await update(p,{private_mode:true});assert.equal(await form(p).count(),0);assert.deepEqual(await calls(p),[]);
 },'ru');
 await run('decision rows and source open are index and identity only',async p=>{
   await button(p,'Decisions').click();
   await record(p,3).getByRole('button',{name:'Open source 1',exact:true}).click();
   assert.deepEqual(await last(p),{action:'work_items_open',payload:{id:3,revision:1,source_index:0}});
   assert.equal(await record(p,3).locator('a').count(),0);
   await button(p,'New decision').click();await form(p).getByLabel('Title').fill('Budget');
   await form(p).getByLabel('Option 1').fill('A');await form(p).getByLabel('Criterion 1').fill('Cost');await form(p).getByLabel('Value 1').fill('CHF 10');
   await form(p).getByLabel('Source URL 1').fill('https://example.invalid/a');
   await button(p,'Add comparison row').click();
   await form(p).getByLabel('Option 2').fill('B');await form(p).getByLabel('Criterion 2').fill('Cost');await form(p).getByLabel('Value 2').fill('CHF 12');
   await button(p,'Save').click();assert.deepEqual((await last(p)).payload.mutation.data,{kind:'decision',title:'Budget',rows:[{option:'A',criterion:'Cost',value:'CHF 10',source_url:'https://example.invalid/a'},{option:'B',criterion:'Cost',value:'CHF 12',source_url:null}]});
 });
 await run('known reading plan and unknown durations remain separate',async p=>{
   await button(p,'Reading queue').click();await p.getByLabel('Available minutes').fill('15');
   assert(await record(p,4).isVisible());assert.equal(await record(p,5).count(),0);assert(await record(p,6).getByText('Unknown duration',{exact:true}).isVisible());
   await p.getByLabel('Available minutes').fill('0');assert.equal(await record(p,4).count(),0);assert(await record(p,6).isVisible());
   await button(p,'New reading item').click();await form(p).getByLabel('Title').fill('A page');await form(p).getByLabel('URL',{exact:true}).fill('https://example.invalid/none');
   await button(p,'Save').click();assert.deepEqual((await last(p)).payload.mutation.data,{kind:'reading',title:'A page',url:'https://example.invalid/none',minutes:null});
 });
 await run('saved-order reading session fits combined budget and skips oversized entries',async p=>{
   const pages=[8,6,null,2,10,1].map((minutes,i)=>({id:i+11,revision:1,done:i===5,data:{kind:'reading',title:'Page '+i,url:'https://reading.invalid/'+i,minutes}}));
   await update(p,{items:pages});await button(p,'Reading queue').click();
   const budget=p.getByLabel('Available minutes');await budget.fill('10');
   assert.deepEqual(await p.locator('[data-work-id]').evaluateAll(es=>es.map(e=>e.dataset.workId)),['11','14','13','16']);
   assert(await p.getByText('Planned: 10 / 10 min',{exact:true}).isVisible());
   await p.getByRole('searchbox').fill('Page 1');
   assert(await p.getByText('Planned: 6 / 10 min',{exact:true}).isVisible());
   await budget.fill('');assert(await p.getByText('Enter a whole number from 0 to 65535.',{exact:true}).isVisible());
   await p.getByRole('searchbox').fill('');await budget.fill('0');assert(await record(p,13).isVisible());
   assert(await p.getByText('Planned: 0 / 0 min',{exact:true}).isVisible());
   assert.deepEqual(await calls(p),[]);
 });
 await run('explicit complete/delete, no optimistic mutation',async p=>{
   await record(p,1).getByRole('button',{name:'Complete',exact:true}).click();
   let m=await last(p);assert.deepEqual(m.payload.mutation,{op:'set_done',id:1,revision:2,done:true});assert(await record(p,1).isVisible());
   await ack(p,{request:m.payload.request,ok:true});assert(await record(p,1).isVisible());
   await update(p,{items:entries.map(x=>x.id===1?{...x,done:true,revision:3}:x)});
   assert.equal(await record(p,1).count(),0);
   await button(p,'Tasks').click();assert(await record(p,1).isVisible());
   await record(p,1).getByRole('button',{name:'Delete',exact:true}).click();assert.equal((await calls(p)).length,1);
   await record(p,1).getByRole('button',{name:'Confirm deletion',exact:true}).click();
   m=await last(p);assert.deepEqual(m.payload.mutation,{op:'remove',id:1,revision:3});
   await ack(p,{request:m.payload.request,ok:false});assert(await record(p,1).isVisible());
 });
 await run('private transition wipes snapshots, drafts and pending request',async p=>{
   await button(p,'New task').click();await form(p).getByLabel('Title').fill('Sensitive draft');await button(p,'Save').click();const m=await last(p);
   await update(p,{private_mode:true,items:entries});
   assert(await p.getByText('Work items are unavailable in private windows.',{exact:true}).isVisible());
   assert.equal(await p.locator('[data-work-id]').count(),0);assert.equal(await form(p).count(),0);
   assert(!(await p.locator('#root').textContent()).includes('Sensitive draft'));
   await ack(p,{request:m.payload.request,ok:true});await update(p,{private_mode:false,items:[]});
   assert.equal(await p.locator('[data-work-id]').count(),0);assert.equal(await form(p).count(),0);assert.equal((await calls(p)).length,1);
 });
 await run('unsafe source does not navigate; explicit date and rejected URL',async p=>{
   await button(p,'Decisions').click();
   await update(p,{items:entries.map(x=>x.id===3?{...x,data:{...x.data,rows:[{option:'A',criterion:'B',value:'C',source_url:'javascript:alert(1)'}]}}:x)});
   assert.equal(await record(p,3).getByRole('button',{name:'Open source 1'}).count(),0);
   assert.deepEqual(await calls(p),[]);
   await button(p,'Deferred').click();await button(p,'New deferred item').click();
   await form(p).getByLabel('Title').fill('Date');
   const url=form(p).getByLabel('URL',{exact:true});
   await url.fill('https://name:pass@example.invalid/');
   await form(p).getByLabel('Due date and local time (optional)').fill('2028-02-29T14:15:16');
   await button(p,'Save').click();
   assert.deepEqual(await calls(p),[]);
   assert(await p.getByText('Enter an HTTP or HTTPS URL without credentials.',{exact:true}).isVisible());
   await url.fill('https://example.invalid/safe');
   await button(p,'Save').click();
   const m=await last(p);
   assert.equal(m.payload.mutation.data.due_at,await p.evaluate(()=>new Date('2028-02-29T14:15:16').getTime()/1000));
   assert.equal(m.payload.mutation.data.context,'');
 });
 await run('destroy/remount ignores old acknowledgements and clears accessible state',async p=>{
   await button(p,'New task').click();await form(p).getByLabel('Title').fill('Old draft');
   await button(p,'Save').click();const old=await last(p);
   await p.evaluate(()=>{
     const prior=component;component.destroy();
     component=LiteRustWorkItems.mount(document.querySelector('#root'),{language:'en',send:(action,payload)=>messages.push({action,payload})});
     prior.update(fixture);
   });
   assert(await p.getByText('Work items are unavailable in private windows.',{exact:true}).isVisible());
   assert.equal(await p.locator('[data-work-id]').count(),0);
   await update(p,{items:entries});
   await button(p,'New task').click();await form(p).getByLabel('Title').fill('New draft');await button(p,'Save').click();
   const next=await last(p);assert(next.payload.request>old.payload.request);
   await ack(p,{request:old.payload.request,ok:true});assert(await button(p,'Save').isDisabled());
   await ack(p,{request:next.payload.request,ok:false});assert.equal(await form(p).getByLabel('Title').inputValue(),'New draft');
 });
 await run('RU narrow at 200% zoom and keyboard',async p=>{
   await p.evaluate(()=>document.documentElement.style.zoom=2);
   await button(p,'Новая задача').focus();await p.keyboard.press('Enter');
   assert(await form(p).isVisible());
   assert.equal(await form(p).getByLabel('Заголовок').evaluate(e=>document.activeElement===e),true);
   await form(p).getByLabel('Заголовок').fill('Проверка');
   assert(await p.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1), 'No horizontal overflow at narrow zoom');
   await button(p,'Отмена').press('Enter');assert.equal(await form(p).count(),0);
   assert.equal(await button(p,'Новая задача').evaluate(e=>e===document.activeElement),true);
   assert.deepEqual(await calls(p),[]);
 },'ru',390);
 }finally{await browser.close();}
 if(failures)process.exitCode=1;
})().catch(e=>{console.error(e);process.exitCode=1});
