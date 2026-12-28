'use strict';
// Real Chromium toolbar events; native IPC is replaced only by a bounded
// fixture/recorder. This does not claim native restore or persistence.
const fs=require('fs'),assert=require('node:assert/strict'),{chromium}=require('playwright');
const file=p=>fs.readFileSync(p,'utf8');
const markup=file('ui/toolbar.html').replace('/* CHECKPOINT_SCRIPT */',()=>file('ui/task-checkpoint.js')).replace('/* CHECKPOINT_CSS */',()=>file('ui/task-checkpoint.css')).replace('/* APPEARANCE_SCRIPT */',()=>file('ui/appearance.js'));
const url='https://paper.test/chapter',why='Reason <img src=x onerror=alert(1)>',notes='Private <script>text</script>\nLine 2';
const row={id:11,workspace:4,why,notes,saved_at:100,tabs:[{url,title:'Chapter',address_shortened:false}],active:0};
const scope={context_key:'12:4',profile_key:'profile-instance-22',scope_key:'source-owner-51',workspace:4,profile_id:'p1',source_tab:3};
const offer={...scope,key:'offer-100',id:11,tab_index:0,url,allow_why:true,allow_notes:true};
const basic={private_mode:false,context_key:scope.context_key,preview_key:'layout-7',active_tabs:[],active_url:url,active_address_shortened:false,entries:[row],items:[],now:120};
const capable={...basic,checkpoint_copy_scope:scope,checkpoint_copy_offers:[offer]};
const proof=(request,fields,changes={})=>({...scope,offer_key:offer.key,id:row.id,tab_index:row.active,url,request,review_nonce:41,destination:'new_ordinary_window',fields,why:fields.why?why:null,notes:fields.notes?notes:null,...changes});
(async()=>{const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});try{
 const p=await browser.newPage({viewport:{width:800,height:700}}),errors=[],network=[];
 p.on('pageerror',e=>errors.push(String(e)));p.on('request',r=>network.push(r.url()));
 await p.addInitScript(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
 await p.goto('about:blank');await p.setContent(markup.replace('<html lang="ru"','<html lang="en"'));
 await p.evaluate(()=>{window.base={...state,tabs:[{id:3,title:'Chapter'}],active:0,url:'https://paper.test/chapter',private_mode:false,current_workspace:4,current_profile:'p1'};browserUpdate(base);window.openPanel('work-center');document.getElementById('checkpoint-view').click()});
 const root=p.locator('#checkpoint-root'),box=root.locator('.ck-confirm');
 const btn=s=>root.getByRole('button',{name:s,exact:true});
 const update=s=>p.evaluate(v=>workCenterUpdate(v),s);
 const log=()=>p.evaluate(()=>sent.filter(x=>x.action.startsWith('checkpoint_')));
 const open=async()=>{if(!await btn('Restore separately').count())await btn('Details').click();await btn('Restore separately').click()};
 const whyBox=()=>box.getByRole('checkbox',{name:'Copy reason',exact:true});
 const notesBox=()=>box.getByRole('checkbox',{name:'Copy task notes',exact:true});
 const review=btn('Review selected copy'),sendCopy=btn('Confirm reviewed copy and restore');
 const count=a=>log().then(l=>l.filter(x=>x.action===a).length);
 await update(basic);await open();assert.equal(await whyBox().count(),0,'old host must not show unbacked copy');
 await btn('Confirm restore').click();
 assert.deepEqual((await log()).at(-1),{action:'checkpoint_restore',id:11,context_key:'12:4'});
 await update(capable);await open();
 assert.equal(await whyBox().count(),1,'eligible authoritative offer is shown');
 assert.equal(await whyBox().isChecked(),false);assert.equal(await notesBox().isChecked(),false);
 assert(await review.isDisabled());assert.equal(await sendCopy.count(),0);
 const prior=await log();await whyBox().check();assert(!(await review.isDisabled()));
 assert.equal(await sendCopy.count(),0);assert.deepEqual(await log(),prior);
 await review.click();const req=(await log()).at(-1);
 assert.deepEqual(req,{action:'checkpoint_copy_preview',context_key:'12:4',profile_key:scope.profile_key,scope_key:scope.scope_key,offer_key:offer.key,id:11,tab_index:0,request:req.request,fields:{why:true,notes:false}});
 assert(Number.isSafeInteger(req.request));assert.equal(await sendCopy.count(),0);
 await update({...capable,checkpoint_copy_preview:proof(req.request-1,req.fields)});
 assert.equal(await sendCopy.count(),0);assert.equal(await count('checkpoint_copy_confirm'),0);
 const preview=proof(req.request,req.fields);
 await update({...capable,checkpoint_copy_preview:preview});
 assert.equal(await sendCopy.count(),1);
 assert.match(await box.locator('.ck-copy-preview').textContent(),/Reason <img/);
 assert.doesNotMatch(await box.locator('.ck-copy-preview').textContent(),/Private/);
 assert.equal(await box.locator('.ck-copy-preview img,.ck-copy-preview script,.ck-copy-preview a').count(),0);
 assert.equal(await count('checkpoint_restore'),1);
 await update({...capable,now:121,checkpoint_copy_preview:preview});assert(await sendCopy.isEnabled());
 await sendCopy.focus();await p.keyboard.press('Enter');
 assert.deepEqual((await log()).at(-1),{...req,action:'checkpoint_copy_confirm',review_nonce:41});
 assert.equal(await count('checkpoint_restore'),1);assert.equal(await count('checkpoint_copy_confirm'),1);
 console.log('PASS actual toolbar: absent capability, default unchecked, exact preview + separate confirmation without raw text');
 // Fresh confirmed request cannot inherit the previous reviewed state.
 await update(capable);await open();assert.equal(await whyBox().isChecked(),false);
 await notesBox().check();await review.click();const req2=(await log()).at(-1);
 await update({...capable,checkpoint_copy_preview:proof(req2.request,req2.fields)});
 await p.evaluate(()=>{window.oldCopy=[...document.querySelectorAll('.ck-confirm button')].find(b=>b.textContent==='Confirm reviewed copy and restore')});
 await btn('Cancel').click();
 assert.equal(await count('checkpoint_copy_confirm'),1);assert.equal(await count('checkpoint_copy_cancel'),1);
 await p.evaluate(()=>oldCopy.click());assert.equal(await count('checkpoint_copy_confirm'),1);
 await open();assert.equal(await notesBox().isChecked(),false);
 // Purely selecting a field never implies transfer. Explicit ordinary fallback
 // is still usable, even after checking a field.
 await notesBox().check();await btn('Restore without copying').click();
 assert.equal(await count('checkpoint_restore'),2);assert.equal(await count('checkpoint_copy_confirm'),1);
 console.log('PASS cancel/reopen/detached click and explicitly ordinary fallback');
 // Same context key but different profile, native owner generation, wrong
 // fields, and private mode invalidate old host preview.
 for(const bad of ['profile','owner','extra-note','private','url','ordinary']){
   await update(capable);await open();await whyBox().check();await review.click();const r=(await log()).at(-1);
   let next={...capable,checkpoint_copy_preview:proof(r.request,r.fields)};
   if(bad==='profile')next.checkpoint_copy_scope={...scope,profile_key:'profile-23'};
   if(bad==='owner')next.checkpoint_copy_scope={...scope,scope_key:'source-owner-52'};
   if(bad==='extra-note')next.checkpoint_copy_preview={...next.checkpoint_copy_preview,notes};
   if(bad==='private')next.private_mode=true;
   if(bad==='url')next.active_url='https://paper.test/other';
   if(bad==='ordinary')next.entries=[{...row,workspace:0}];
   await update(next);assert.equal(await sendCopy.count(),0, bad);
   await update({...capable,checkpoint_copy_preview:proof(r.request,r.fields)});
   assert.equal(await sendCopy.count(),0,'stale reply revived: '+bad);
   if(await btn('Cancel').count())await btn('Cancel').click();
 }
 assert.equal(await count('checkpoint_copy_confirm'),1);
 console.log('PASS profile/owner/private/foreign page and extra-field rejection; stale replies never resurrect selection');
 // Active toolbar panel is part of authority: leaving Work Center or changing
 // subpanel destroys a reviewed confirmation, cannot revive on reopen.
 await update(capable);await open();await whyBox().check();await review.click();const r3=(await log()).at(-1);
 await update({...capable,checkpoint_copy_preview:proof(r3.request,r3.fields)});
 assert.equal(await sendCopy.count(),1);
 await p.evaluate(()=>{window.oldCopy=[...document.querySelectorAll('.ck-confirm button')].find(b=>b.textContent==='Confirm reviewed copy and restore');window.openPanel(null);window.openPanel('work-center');oldCopy.click()});
 assert.equal(await sendCopy.count(),0);assert.equal(await count('checkpoint_copy_confirm'),1);
 await open();await whyBox().check();await review.click();const r4=(await log()).at(-1);
 await update({...capable,checkpoint_copy_preview:proof(r4.request,r4.fields)});
 await p.locator('#work-items-view').click();await p.locator('#checkpoint-view').click();
 assert.equal(await sendCopy.count(),0);
 assert.deepEqual(errors,[]);assert.deepEqual(network,[]);
 console.log('PASS hiding actual panel/subpanel dismisses reviewed copy, no DOM/network errors');
 // A mismatching host response to an already reviewed request must reset
 // the review, not silently update text or nonce under the confirm button.
 await update(capable);await open();await whyBox().check();await review.click();const r5=(await log()).at(-1);
 await update({...capable,checkpoint_copy_preview:proof(r5.request,r5.fields)});
 assert.equal(await sendCopy.count(),1);
 await update({...capable,checkpoint_copy_preview:proof(r5.request,r5.fields,{review_nonce:42})});
 assert.equal(await sendCopy.count(),0);
 await update({...capable,checkpoint_copy_preview:proof(r5.request,r5.fields)});
 assert.equal(await sendCopy.count(),0);
 await btn('Cancel').click();
 await update({...capable,checkpoint_copy_offers:[offer,offer]});await open();
 assert.equal(await whyBox().count(),0,'ambiguous offers refused');await btn('Cancel').click();
 // Even coherent delayed old host payload is not enough when the real
 // toolbar's profile, selected tab or loading state is different.
 for(const unrelated of [{current_profile:'p2'},{tabs:[{id:88,title:'Same URL'}]},{loading:true},{current_workspace:7}]){
   await p.evaluate(change=>browserUpdate({...base,...change}),unrelated);
   await update(capable);await open();
   assert.equal(await whyBox().count(),0,'outer toolbar mismatch');
   await btn('Cancel').click();
   await p.evaluate(()=>browserUpdate(base));
 }
 await p.close();
 const ru=await browser.newPage({viewport:{width:390,height:700}}),ruErrors=[];
 ru.on('pageerror',e=>ruErrors.push(String(e)));
 await ru.addInitScript(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
 await ru.goto('about:blank');await ru.setContent(markup);
 await ru.evaluate(()=>{window.base={...state,tabs:[{id:3,title:'Глава'}],active:0,url:'https://paper.test/chapter',private_mode:false,current_workspace:4,current_profile:'p1'};browserUpdate(base);window.openPanel('work-center');document.getElementById('checkpoint-view').click()});
 const long='Наблюдение <img src=x>\n'+'Ж'.repeat(1000)+'\nПоследняя строка';
 const ruState={...capable,entries:[{...row,why:'Причина',notes:long}]};
 await ru.evaluate(s=>workCenterUpdate(s),ruState);
 const rr=ru.locator('#checkpoint-root');
 const rb=name=>rr.getByRole('button',{name,exact:true});
 await rb('Подробнее').click();await rb('Открыть отдельно').click();
 const noteBox=rr.getByRole('checkbox',{name:'Копировать заметки задачи',exact:true});
 await noteBox.focus();await ru.keyboard.press('Space');
 assert(await noteBox.isChecked());
 await rb('Проверить выбранный текст').click();
 const rru=await ru.evaluate(()=>sent.filter(x=>x.action==='checkpoint_copy_preview').at(-1));
 assert.deepEqual(rru.fields,{why:false,notes:true});
 await ru.evaluate(s=>workCenterUpdate(s),{...ruState,checkpoint_copy_preview:proof(rru.request,rru.fields,{notes:long})});
 const fullPreview=rr.locator('.ck-copy-preview');
 assert((await fullPreview.textContent()).includes(long));
 assert.equal(await fullPreview.locator('img,script').count(),0);
 await ru.evaluate(()=>document.body.style.zoom='1.5');
 assert.equal(await fullPreview.evaluate(el=>el.scrollWidth<=el.clientWidth+2),true);
 await rb('Подтвердить копирование и открытие').focus();await ru.keyboard.press('Enter');
 assert.deepEqual(await ru.evaluate(()=>sent.filter(x=>x.action==='checkpoint_copy_confirm')),[{...rru,action:'checkpoint_copy_confirm',review_nonce:41}]);
 assert.deepEqual(ruErrors,[]);
 console.log('PASS unchanged-nonce review, ambiguous offers, Russian keyboard and narrow 150% full literal preview');
 await ru.close();
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1});
