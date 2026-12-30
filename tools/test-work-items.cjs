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
async function pageFixture(browser,language='en',width=760,timezoneId){
  const p=await browser.newPage({viewport:{width,height:720},timezoneId});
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
async function test(browser,name,fn,language='en',width=760,timezoneId){
 const {p,errors,requests}=await pageFixture(browser,language,width,timezoneId);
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
 await run('late task save or refusal never steals another control focus',async p=>{
   await p.evaluate(()=>{const input=document.createElement('input');input.id='external-editor';document.body.append(input);});
   const outside=p.locator('#external-editor');
   await button(p,'New task').click();await form(p).getByLabel('Title').fill('Pending task');
   await button(p,'Save').click();let m=await last(p);
   await outside.fill('Unrelated draft');await outside.focus();
   await outside.evaluate(e=>e.setSelectionRange(2,6));
   await ack(p,{request:m.payload.request,ok:false});
   assert(await outside.evaluate(e=>e===document.activeElement),'late refusal leaves external focus alone');
   assert.equal(await form(p).getByLabel('Title').inputValue(),'Pending task');
   await button(p,'Save').click();m=await last(p);
   await outside.focus();
   await ack(p,{request:m.payload.request,ok:true});
   assert.equal(await form(p).count(),0);
   assert(await outside.evaluate(e=>e===document.activeElement),'late success leaves external focus alone');
   assert.deepEqual(await outside.evaluate(e=>[e.selectionStart,e.selectionEnd]),[2,6]);
 });
 await run('decision source action focus cannot move to a replaced row',async p=>{
   await button(p,'Decisions').click();
   const source=record(p,3).getByRole('button',{name:'Open source 1',exact:true});
   await source.focus();assert(await source.evaluate(e=>e===document.activeElement));
   await update(p,{items:entries.map(x=>x.id===3?{...x,revision:2,data:{...x.data,rows:[{option:'Different',criterion:'Cost',value:'New',source_url:'https://example.invalid/different'}]}}:x)});
   assert(await button(p,'Decisions').evaluate(e=>e===document.activeElement),'replaced row cannot inherit navigation focus');
   await p.keyboard.press('Enter');assert.deepEqual(await calls(p),[]);
   await source.focus();await p.keyboard.press('Enter');
   assert.deepEqual(await last(p),{action:'work_items_open',payload:{id:3,revision:2,source_index:0}});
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
 // The native host accepts valid HTTP(S) sources. This review is a local UI
 // choice before mutation, not a new native authorization boundary.
 for(const language of ['en','ru']){
   const l=language==='en'
     ?{create:'New decision',title:'Title',add:'Add comparison row',option:'Option',criterion:'Criterion',value:'Value',url:'Source URL',save:'Save',row:'Row',remove:'Remove comparison row',edit:'Edit',review:'I checked'}
     :{create:'Новое решение',title:'Заголовок',add:'Добавить строку сравнения',option:'Вариант',criterion:'Критерий',value:'Значение',url:'URL источника',save:'Сохранить',row:'Строка',remove:'Удалить строку сравнения',edit:'Редактировать',review:'Я проверил'};
   const field=(p,label)=>form(p).getByLabel(label,{exact:true});
   const review=(p,i)=>form(p).getByRole('checkbox',{name:new RegExp('^'+l.row+' '+i+': '+l.review)});
   const fillRow=async(p,i)=>{for(const key of ['option','criterion','value'])await field(p,l[key]+' '+i).fill(key+' '+i);};
   await run('decision deep links require independent exact-address review '+language,async p=>{
     await button(p,l.create).click();await field(p,l.title).fill('Compare sources');
     await fillRow(p,1);await button(p,l.add).click();await fillRow(p,2);
     await field(p,l.url+' 1').fill('https://example.invalid/a?ref=one');
     await field(p,l.url+' 2').fill('https://example.invalid/b#details');
     await button(p,l.save).click();assert.deepEqual(await calls(p),[],'unchecked deep links are not persisted');
     assert(await review(p,1).evaluate(n=>n===document.activeElement));
     await review(p,1).check();await button(p,l.save).click();assert.deepEqual(await calls(p),[],'one review cannot authorize both rows');
     assert(await review(p,2).evaluate(n=>n===document.activeElement));
     await review(p,2).check();await field(p,l.url+' 1').fill('https://example.invalid/a?ref=two');
     assert(!(await review(p,1).isChecked()));assert(await review(p,2).isChecked());
     await button(p,l.save).click();assert.deepEqual(await calls(p),[],'an edited address needs fresh review');
     await review(p,1).check();await button(p,l.save).click();const all=await calls(p);
     assert.equal(all.length,1);assert.equal(all[0].action,'work_items_mutate');
     assert.deepEqual(all[0].payload.mutation.data.rows.map(r=>r.source_url),['https://example.invalid/a?ref=two','https://example.invalid/b#details']);
   },language);
   await run('decision review stays with its row on edit, removal and renumbering '+language,async p=>{
     const source='https://example.invalid/source?ref=existing';
     const item={...entries[2],data:{...entries[2].data,rows:[{...entries[2].data.rows[0],source_url:source}]}};
     await update(p,{items:[item]});await record(p,3).getByRole('button',{name:l.edit,exact:true}).click();
     await field(p,l.value+' 1').fill('13 kg');assert.equal(await form(p).getByRole('checkbox').count(),0);
     await button(p,l.save).click();const prior=await last(p);assert.equal(prior.payload.mutation.data.rows[0].source_url,source);
     await ack(p,{request:prior.payload.request,ok:true});await update(p,{items:[{...item,revision:2,data:prior.payload.mutation.data}]});
     await record(p,3).getByRole('button',{name:l.edit,exact:true}).click();
     await button(p,l.add).click();await fillRow(p,2);await field(p,l.url+' 2').fill(source);
     await button(p,l.save).click();assert.equal((await calls(p)).length,1,'new row cannot inherit unchanged row approval');
     await button(p,l.remove+' 1').click();assert(!(await review(p,1).isChecked()));await button(p,l.save).click();
     assert.equal((await calls(p)).length,1,'renumbering does not grant consent');
     await review(p,1).check();await button(p,l.save).click();const all=await calls(p);
     assert.equal(all.length,2);assert(all.every(x=>x.action==='work_items_mutate'));
     assert.equal(all[1].payload.mutation.revision,2);
     assert.deepEqual(all[1].payload.mutation.data.rows,[{option:'option 2',criterion:'criterion 2',value:'value 2',source_url:source}]);
   },language);
 }
 // A saved article outside the current plan must remain manageable from
 // Reading Queue itself; changing the budget is only a view, not a mutation.
 for(const language of ['en','ru'])await run('reading queue retains skipped records, actions and focus '+language,async p=>{
   const text=language==='ru'
     ?{reading:'Очередь чтения',unfinished:'Незавершённые',budget:'Свободные минуты',plan:'Запланировано',outside:'Не помещаются',unplanned:'Не запланированы',unknown:'Неизвестное время чтения',completed:'Завершённое чтение',open:'Открыть страницу',edit:'Редактировать',minutes:'Оценка в минутах (необязательно)',save:'Сохранить',done:'Завершить',reopen:'Возобновить',suffix:'мин'}
     :{reading:'Reading queue',unfinished:'Unfinished',budget:'Available minutes',plan:'Planned',outside:'Outside available time',unplanned:'Not planned',unknown:'Reading time unknown',completed:'Completed reading',open:'Open page',edit:'Edit',minutes:'Estimated minutes (optional)',save:'Save',done:'Complete',reopen:'Reopen',suffix:'min'};
   const items=[5,12,9,null,1].map((minutes,i)=>({id:21+i,revision:1,done:i===4,data:{kind:'reading',title:'Article '+i,url:'https://reading.invalid/'+i,minutes}}));
   const section=name=>p.getByRole('region',{name,exact:true});
   const ids=region=>region.locator('[data-work-id]').evaluateAll(es=>es.map(e=>Number(e.dataset.workId)));
   const expectGroups=async(plan,outside,unknown,done,label=text.outside)=>{
     const groups=[[text.plan,plan],[label,outside],[text.unknown,unknown],[text.completed,done]];
     for(const [name,expected] of groups){
       if(expected.length){
         assert(await section(name).isVisible(),'Labeled reading group is visible: '+name);
         assert(await section(name).getByRole('heading',{name,exact:true}).isVisible());
         assert.deepEqual(await ids(section(name)),expected,name);
       }else assert.equal(await section(name).count(),0,name);
     }
     const all=await ids(p.locator('.wi-list'));
     assert.equal(all.length,new Set(all).size,'No duplicate cards');
     assert.deepEqual([...all].sort((a,b)=>a-b),[21,22,23,24,25],'Every saved item remains reachable');
   };
   await update(p,{items});await button(p,text.reading).click();
   const budget=p.getByLabel(text.budget);
   await budget.fill('15');
   assert(await p.getByText(text.plan+': 14 / 15 '+text.suffix,{exact:true}).isVisible());
   assert(await record(p,22).isVisible(),'The saved 12-minute article remains visible outside a 15-minute plan');
   await expectGroups([21,23],[22],[24],[25]);
   for(const [width,zoom] of [[280,1],[690,1],[390,2]]){
     await p.setViewportSize({width,height:720});await p.evaluate(zoom=>document.documentElement.style.zoom=zoom,zoom);
     assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),'Reading groups must fit '+width+' at zoom '+zoom);
     await expectGroups([21,23],[22],[24],[25]);
   }
   await budget.fill('30');await expectGroups([21,22,23],[],[24],[25]);
   assert(await budget.evaluate(e=>e===document.activeElement),'Budget keeps keyboard focus while the cards move');
   await budget.fill('');await expectGroups([],[21,22,23],[24],[25],text.unplanned);
   await budget.fill('0');await expectGroups([],[21,22,23],[24],[25]);
   await budget.fill('15');
   await button(p,text.unfinished).click();await button(p,text.reading).click();
   await expectGroups([21,23],[22],[24],[25]);
   assert.deepEqual(await calls(p),[],'Changing view and budget sends no commands');

   const skipped=record(p,22);
   await skipped.getByRole('button',{name:text.open,exact:true}).focus();
   await p.keyboard.press('Enter');
   assert.deepEqual(await calls(p),[{action:'work_items_open',payload:{id:22,revision:1}}],'Only explicit Open sends the opaque source command');
   await skipped.getByRole('button',{name:text.edit,exact:true}).focus();await p.keyboard.press('Enter');
   assert.equal(await form(p).getByLabel(text.minutes).inputValue(),'12');
   await form(p).getByLabel(text.minutes).fill('4');await button(p,text.save).press('Enter');
   const edit=await last(p);
   assert.deepEqual(edit.payload.mutation,{op:'replace',id:22,revision:1,data:{...items[1].data,minutes:4}});
   // Before the authoritative response/snapshot, budget membership is unchanged.
   await expectGroups([21,23],[22],[24],[25]);
   await ack(p,{request:edit.payload.request,ok:true});
   items[1]={...items[1],revision:2,data:edit.payload.mutation.data};
   await update(p,{items});
   await expectGroups([21,22],[23],[24],[25]);

   await record(p,23).getByRole('button',{name:text.done,exact:true}).press('Enter');
   const done=await last(p);
   assert.deepEqual(done.payload.mutation,{op:'set_done',id:23,revision:1,done:true});
   await ack(p,{request:done.payload.request,ok:true});
   items[2]={...items[2],revision:2,done:true};await update(p,{items});
   await expectGroups([21,22],[],[24],[23,25]);
   await record(p,23).getByRole('button',{name:text.reopen,exact:true}).press('Enter');
   const reopen=await last(p);
   assert.deepEqual(reopen.payload.mutation,{op:'set_done',id:23,revision:2,done:false});
   await ack(p,{request:reopen.payload.request,ok:true});
   items[2]={...items[2],revision:3,done:false};await update(p,{items});
   await expectGroups([21,22],[23],[24],[25]);
   // Reopen a fresh panel using only the current host snapshot (no disk or mock
   // persistence claims). The current budget is a local control, not a save.
   await p.evaluate(language=>{
     component.destroy();
     window.component=LiteRustWorkItems.mount(document.querySelector('#root'),{language,send:(action,payload)=>messages.push({action,payload})});
     component.update(fixture);
   },language);
   await button(p,text.reading).click();await budget.fill('15');
   await expectGroups([21,22],[23],[24],[25]);
   const actions=await calls(p);assert.deepEqual(actions.map(x=>x.action),['work_items_open','work_items_mutate','work_items_mutate','work_items_mutate']);
   assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),'Reading controls still fit after updates');
 },language,390);
 for(const language of ['en','ru'])await run('reading action focus cannot cross a changed work context '+language,async p=>{
   const text=language==='ru'?{reading:'Очередь чтения',unfinished:'Незавершённые',open:'Открыть страницу',budget:'Свободные минуты'}:
     {reading:'Reading queue',unfinished:'Unfinished',open:'Open page',budget:'Available minutes'};
   const item=entries.find(e=>e.id===4);
   await update(p,{context_key:'1:1',items:[item]});
   await button(p,text.reading).click();await p.getByLabel(text.budget).fill('15');
   const open=record(p,4).getByRole('button',{name:text.open,exact:true});
   await open.focus();assert(await open.evaluate(e=>document.activeElement===e));
   // Work items are profile-local and still visible with the same opaque ID
   // after a workspace switch. Old keyboard action focus belongs to old scope.
   await update(p,{context_key:'1:2',items:[item]});
   const focusIsSafe=await button(p,text.unfinished).evaluate(e=>document.activeElement===e);
   await p.keyboard.press('Enter');assert.deepEqual(await calls(p),[],'a subsequent Enter must not open a page by inherited focus');
   assert(focusIsSafe,'scope reset must not carry the old Open action focus');
   await button(p,text.reading).click();
   assert.equal(await p.getByLabel(text.budget).inputValue(),'30');
   await p.evaluate(()=>{const b=document.createElement('button');b.id='external-owner';document.body.appendChild(b);b.focus()});
   await update(p,{context_key:'1:3',items:[item]});
   assert.equal(await p.evaluate(()=>document.activeElement.id),'external-owner','scope reset cannot steal focus from outside this component');
   assert.deepEqual(await calls(p),[]);
 },language,390);

 await run('known reading plan and unknown durations remain separate',async p=>{
   await button(p,'Reading queue').click();await p.getByLabel('Available minutes').fill('15');
   assert(await record(p,4).isVisible());assert(await p.getByRole('region',{name:'Outside available time',exact:true}).locator('[data-work-id="5"]').isVisible());assert(await record(p,6).getByText('Unknown duration',{exact:true}).isVisible());
   await p.getByLabel('Available minutes').fill('0');assert(await record(p,4).isVisible());assert(await p.getByRole('region',{name:'Outside available time',exact:true}).locator('[data-work-id="4"]').isVisible());assert(await record(p,6).isVisible());
   await button(p,'New reading item').click();await form(p).getByLabel('Title').fill('A page');await form(p).getByLabel('URL',{exact:true}).fill('https://example.invalid/none');
   await button(p,'Save').click();assert.deepEqual((await last(p)).payload.mutation.data,{kind:'reading',title:'A page',url:'https://example.invalid/none',minutes:null});
 });
 await run('saved-order reading session fits combined budget and skips oversized entries',async p=>{
   const pages=[8,6,null,2,10,1].map((minutes,i)=>({id:i+11,revision:1,done:i===5,data:{kind:'reading',title:'Page '+i,url:'https://reading.invalid/'+i,minutes}}));
   await update(p,{items:pages});await button(p,'Reading queue').click();
   const budget=p.getByLabel('Available minutes');await budget.fill('10');
   assert.deepEqual(await p.locator('[data-work-id]').evaluateAll(es=>es.map(e=>e.dataset.workId)),['11','14','12','15','13','16']);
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
 // The later occurrence of a repeated local DST hour is a valid saved UTC
 // deadline. Editing other fields must not silently choose the earlier hour.
 for(const spec of [
   {language:'en',timezone:'America/New_York',utc:'2025-11-02T06:30:00Z',local:'2025-11-02T01:30',changed:'2025-11-02T03:15:16',edit:'Edit',save:'Save',title:'Title',context:'Context'},
   {language:'ru',timezone:'Europe/Zurich',utc:'2025-10-26T01:30:00Z',local:'2025-10-26T02:30',changed:'2025-10-26T04:15:16',edit:'Редактировать',save:'Сохранить',title:'Заголовок',context:'Контекст'}
 ])await run('deferred exact saved UTC deadline survives duplicate local DST hour '+spec.timezone,async p=>{
   const at=Date.parse(spec.utc)/1000;
   const stored={id:2,revision:7,done:false,data:{...entries[1].data,due_at:at}};
   assert.equal(await p.evaluate(local=>new Date(local).getTime()/1000,spec.local),at-3600,'fixture must exercise later repeated hour, not ordinary time');
   await update(p,{items:[stored],now:at-1});
   assert.equal(await record(p,2).locator('.wi-due').count(),0);
   await record(p,2).getByRole('button',{name:spec.edit,exact:true}).click();
   const due=form(p).locator('input[type=datetime-local]');
   assert.equal(await due.inputValue(),spec.local);
   await form(p).getByLabel(spec.title,{exact:true}).fill('Updated title');
   await form(p).getByLabel(spec.context,{exact:true}).fill('Updated context');
   assert.deepEqual(await calls(p),[],'no mutation before explicit save');
   await button(p,spec.save).click();let msg=await last(p);
   assert.equal(msg.action,'work_items_mutate');
   assert.deepEqual(msg.payload.mutation,{op:'replace',id:2,revision:7,data:{...stored.data,title:'Updated title',context:'Updated context',due_at:at}},'non-time edit must preserve exact later UTC deadline');
   await ack(p,{request:msg.payload.request,ok:true});
   const revised={...stored,revision:8,data:msg.payload.mutation.data};
   await update(p,{items:[revised],now:at-1});assert.equal(await record(p,2).locator('.wi-due').count(),0);
   await update(p,{now:at});assert.equal(await record(p,2).locator('.wi-due').count(),1);
   // A genuinely changed time is still converted using local-time rules.
   await record(p,2).getByRole('button',{name:spec.edit,exact:true}).click();
   await form(p).locator('input[type=datetime-local]').fill(spec.changed);
   await button(p,spec.save).click();msg=await last(p);
   assert.equal(msg.payload.mutation.revision,8);
   assert.equal(msg.payload.mutation.data.due_at,await p.evaluate(value=>new Date(value).getTime()/1000,spec.changed));
   await ack(p,{request:msg.payload.request,ok:true});
   await update(p,{items:[{...revised,revision:9,data:msg.payload.mutation.data}]});
   // Clearing the deadline is a separate explicit edit; context-only stays supported.
   await record(p,2).getByRole('button',{name:spec.edit,exact:true}).click();
   await form(p).locator('input[type=datetime-local]').fill('');
   await button(p,spec.save).click();msg=await last(p);
   assert.equal(msg.payload.mutation.revision,9);
   assert.equal(msg.payload.mutation.data.due_at,null);
   assert.equal(msg.payload.mutation.data.context,'Updated context');
   assert.equal((await calls(p)).length,3);assert((await calls(p)).every(x=>x.action==='work_items_mutate'));
 },spec.language,390,spec.timezone);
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
