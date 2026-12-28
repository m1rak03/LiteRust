const {chromium}=require('playwright'), assert=require('node:assert/strict'),fs=require('node:fs');
(async()=>{
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try {
 const p=await b.newPage({viewport:{width:720,height:800}}); const errors=[];p.on('pageerror',e=>errors.push(e.message));
 await p.setContent('<main id="host"></main>');
 for(const f of ['office-editor','office-print','office-sheets','office-formats'])await p.addScriptTag({content:fs.readFileSync('ui/'+f+'.js','utf8')});
 assert(fs.existsSync('ui/office-host.js'),'Office host bridge missing');
 await p.addScriptTag({content:fs.readFileSync('ui/office-host.js','utf8')});
 await p.evaluate(()=>{window.sent=[];window.host=LiteRustOfficeHost.mount(document.getElementById('host'),{language:'ru',send:(action,data)=>sent.push({action,...data})})});
 const last=()=>p.evaluate(()=>sent.at(-1));
 const rev={session:'0123456789abcdef0123456789abcdef',sequence:0};
 let r=await last(); assert.equal(r.action,'office_load');
 await p.evaluate(({r,rev})=>host.reply({request:r.request,ok:true,revision:rev,document:{title:'',blocks:[{kind:'paragraph',runs:[]}]}}),{r,rev});
 await p.locator('.office-editor__title').fill('Заявление');await p.locator('.office-editor__body').fill('Проверка печати № 71');
 await p.locator('[data-office-action=save]').click();r=await last();assert.equal(r.action,'office_save');assert.deepEqual(r.expected,rev);assert.equal(r.document.title,'Заявление');assert.equal(r.save_as,false);
 await p.locator('.office-editor__body').fill('Новая правка');
 const rev1={...rev,sequence:1};
 await p.evaluate(({r,rev1})=>host.reply({request:r.request,ok:true,revision:rev1}),{r,rev1});
 assert(await p.locator('.office-editor__status[data-state=dirty]').isVisible());assert.equal((await last()).action,"office_ack");assert.equal((await last()).dirty,true);
 await p.locator('#office-paper').selectOption('Letter');await p.locator('#office-orientation').selectOption('landscape');await p.locator('#office-margins').fill('20');
 await p.locator('[data-office-action=preview]').click();r=await last();assert.equal(r.action,'office_prepare');assert.deepEqual(r.expected,rev1);assert.deepEqual(r.layout,{paper:'Letter',orientation:'landscape',margins:20});
 const rev2={...rev,sequence:2};
 await p.evaluate(({r,rev2})=>host.reply({request:r.request,ok:true,revision:rev2}),{r,rev2});
 assert.match(await p.locator('#office-preview-page').innerText(),/Новая правка/);
 await p.locator('#office-pdf').click();let q=await last();assert.equal(q.action,'office_output');assert.deepEqual(q.expected,rev2);assert.equal(q.pdf,true);assert.equal(q.preview_request,r.request);
 await p.evaluate(q=>host.reply({request:q.request,ok:true,revision:{session:'0123456789abcdef0123456789abcdef',sequence:2}}),q);
 const outputs=await p.evaluate(()=>sent.filter(x=>x.action==='office_output').length);await p.locator('.office-editor__body').fill('Еще правка');await p.locator('#office-pdf').click();assert.equal(await p.evaluate(()=>sent.filter(x=>x.action==='office_output').length),outputs,'stale preview must not print');
 await p.locator('[data-office-action=preview]').click();let r3=await last();assert.equal(r3.action,'office_prepare');
 await p.locator('#office-margins').fill('21');
 await p.evaluate(({r3,rev2})=>host.reply({request:r3.request,ok:true,revision:{...rev2,sequence:3}}),{r3,rev2});
 assert(await p.locator('#office-preview').isHidden(),'layout change during request invalidates stale preview');
 // The editor stays writable while native preparation is pending. A reply
 // for the superseded draft must acknowledge its native revision, not render
 // that draft or enable output. Count DOM insertions, not elapsed time.
 let nextRevision={...rev2,sequence:3};
 await p.evaluate(()=>{
   const page=document.querySelector('#office-preview-page');
   window.staleRenders=new MutationObserver(()=>{});
   staleRenders.observe(page,{childList:true});
 });
 const observed={rendered:0,visible:0,outputEnabled:0};
 for(let i=0;i<6;i++){
   await p.locator('[data-office-action=preview]').click();
   const job=await last();assert.equal(job.action,'office_prepare');assert.deepEqual(job.expected,nextRevision);
   await p.locator('.office-editor__body').fill('Черновик '+i);
   nextRevision={...nextRevision,sequence:nextRevision.sequence+1};
   const result=await p.evaluate(({job,nextRevision})=>{
     staleRenders.takeRecords();
     host.reply({request:job.request,ok:true,revision:nextRevision});
     return {rendered:staleRenders.takeRecords().reduce((sum,record)=>sum+record.addedNodes.length,0),
       visible:Number(!document.querySelector('#office-preview').hidden),
       outputEnabled:Number(!document.querySelector('#office-pdf').disabled||!document.querySelector('#office-native-print').disabled)};
   },{job,nextRevision});
   for(const key of Object.keys(observed))observed[key]+=result[key];
   const ack=await last();assert.equal(ack.action,'office_ack');assert.equal(ack.request,job.request);assert.equal(ack.dirty,true);
 }
 assert.deepEqual(observed,{rendered:0,visible:0,outputEnabled:0},'superseded preview replies must not render or enable output');
 await p.evaluate(()=>staleRenders.disconnect());
 await p.locator('[data-office-action=preview]').click();const current=await last();
 assert.equal(current.action,'office_prepare');assert.deepEqual(current.expected,nextRevision);
 nextRevision={...nextRevision,sequence:nextRevision.sequence+1};
 await p.evaluate(({current,nextRevision})=>host.reply({request:current.request,ok:true,revision:nextRevision}),{current,nextRevision});
 assert.equal(await p.locator('#office-preview-page p').innerText(),'Черновик 5');
 assert.equal(await p.locator('#office-preview-page h1').innerText(),'Заявление');
 assert(await p.locator('#office-pdf').isEnabled());
 await p.locator('#office-pdf').click();const latest=await last();
 assert.equal(latest.action,'office_output');assert.equal(latest.preview_request,current.request);assert.deepEqual(latest.expected,nextRevision);
 console.log('PASS: 6 superseded preview replies, 0 stale insertions / visible previews / enabled outputs; current draft still prepares and outputs');
 // A document PDF request is still outstanding. The sheet remains editable,
 // but the shared host cannot accept another native save until the reply arrives.
 await p.locator('#office-sheets').click();
 const sheetSave=p.locator('#office-sheet-host [data-action=save-file]');
 const sheetSaves=()=>p.evaluate(()=>sent.filter(x=>x.action==='office_sheet_save'));
 await p.locator('#office-sheet-host [data-action=edit]').fill('Строка для сохранения');
 await sheetSave.click();
 assert.equal((await sheetSaves()).length,0,'busy host must not dispatch a second operation');
 await p.evaluate(({latest,nextRevision})=>host.reply({request:latest.request,ok:false,revision:nextRevision}),{latest,nextRevision});
 assert.equal((await last()).sheet_dirty,true);
 assert(await sheetSave.isEnabled(),'sheet save must be retryable after an undispatched request');
 assert.equal(await p.locator('#office-sheet-host [data-cell=A1]').innerText(),'Строка для сохранения');
 await sheetSave.click();
 const [retry]=await sheetSaves();assert.equal((await sheetSaves()).length,1);assert.deepEqual(retry.expected,nextRevision);
 assert.deepEqual(retry.sheet.rows[0][0],{kind:'text',value:'Строка для сохранения'});
 assert(await sheetSave.isDisabled(),'a dispatched save still requires a native reply');
 await p.evaluate(({retry,nextRevision})=>host.reply({request:retry.request,ok:true,revision:nextRevision}),{retry,nextRevision});
 assert.equal((await last()).sheet_dirty,false);assert(await sheetSave.isEnabled());
 console.log('PASS sheet save refused while PDF pending: no IPC, draft retained, retry dispatched once and acknowledged');
 assert.deepEqual(errors,[]);
 console.log('PASS: bound load, save acknowledgement, preview revision and stale output guard');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exit(1)});
