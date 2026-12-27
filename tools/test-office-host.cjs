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
 assert.deepEqual(errors,[]);
 console.log('PASS: bound load, save acknowledgement, preview revision and stale output guard');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exit(1)});
