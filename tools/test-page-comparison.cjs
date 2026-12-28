// Real toolbar, real button events. Only native IPC/document notifications are fixtures.
const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
const read=name=>fs.readFileSync('ui/'+name,'utf8');
const toolbar=read('toolbar.html').replace('/* APPEARANCE_SCRIPT */',read('appearance.js'))
 .replace('/* PAGE_EVIDENCE_CSS */',read('page-evidence-panel.css'))
 .replace('/* PAGE_EVIDENCE_SCRIPT */',read('page-evidence-panel.js'));
(async()=>{
 const browser=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 let failures=0;
 try{for(const lang of ['ru','en']){
  async function check(name,run){
   const p=await browser.newPage({viewport:{width:390,height:650}}),errors=[],network=[];
   p.on('pageerror',e=>errors.push(e.message));p.on('request',req=>network.push(req.url()));
   try{
    await p.addInitScript(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
    await p.goto('about:blank');await p.setContent(toolbar.replace('<html lang="ru"','<html lang="'+lang+'"'));
    await p.evaluate(()=>{
     const url='https://example.invalid/';window.doc={tab:7,view:3,navigation:8};
     browserUpdate({...state,tabs:[{id:7,title:'A'}],active:0,url,translation_document:doc,private_mode:false,window_count:1,current_workspace:0});
     window.row={id:12,kind:'live_bookmark',source:url,literal:'OLD',annotation:null,saved_at:3};
     window.onPage={private_mode:false,supported:true,scope:'42:0',context:'42:0:7:3:8:'+url,can_capture:true,busy:false,offer:null,entries:[]};
     window.inPanel={...onPage,context:null,can_capture:false,entries:[row]};
     pageEvidenceUpdate(onPage);openPanel('page-evidence');pageEvidenceUpdate(inPanel);
    });
    const result=p.locator('[data-evidence=comparison]'),notice=p.locator('[data-evidence=notice]');
    const commands=()=>p.evaluate(()=>sent.filter(x=>x.action==='page_evidence').map(x=>x.command));
    const start=async()=>{await p.locator('[data-evidence=prepare-compare]').click();await p.evaluate(()=>pageEvidenceUpdate(onPage));await p.locator('#page-evidence-quick').focus();await p.keyboard.press('Enter');const cmd=(await commands()).at(-1);assert.equal(cmd.kind,'start');assert.equal(cmd.operation.id,12);return cmd.request};
    const reply=(request,status,comparison)=>p.evaluate(x=>pageEvidenceReply(x),{request,status,comparison});
    const done=async(saved='OLD',current='DIFFERENT')=>{const r=await start();await reply(r,'different',{saved,current});await p.evaluate(()=>pageEvidenceUpdate(inPanel));assert(await result.isVisible());return r};
    await run({p,start,done,reply,result,notice,commands});
    assert.deepEqual(errors,[]);assert.deepEqual(network,[]);console.log('PASS',lang,name);
   }catch(error){++failures;console.error('FAIL',lang,name,error.message)}finally{await p.close()}
  }
  await check('rejected repeat cannot show old result',async({p,done,start,reply,result,notice})=>{
   const previous=await done();const request=await start();await reply(request,'wrong_source');
   await reply(previous,'different',{saved:'IGNORED',current:'LATE'});await p.evaluate(()=>{openPanel('page-evidence');pageEvidenceUpdate(inPanel)});
   assert.equal(await notice.textContent(),lang==='en'?'Open the exact saved address.':'Откройте точный исходный адрес.');
   assert.equal(await result.textContent(),'');assert(await result.isHidden());
  });
  await check('cleared on preparation and while pending',async({p,done,result})=>{
   await done();await p.locator('[data-evidence=prepare-compare]').click();
   assert.equal(await result.textContent(),'');await p.evaluate(()=>pageEvidenceUpdate(onPage));await p.locator('#page-evidence-quick').click();
   assert.equal(await result.textContent(),'');
  });
  await check('cancel or document switch rejects late results',async({p,start,done,reply,result})=>{
   await done();await p.locator('#page-evidence .close-panel').click();assert.equal(await result.textContent(),'');
   await p.evaluate(()=>{openPanel('page-evidence');pageEvidenceUpdate(inPanel)});
   let request=await start();await p.evaluate(()=>openPanel('tools'));await reply(request,'different',{saved:'X',current:'Y'});
   assert(await p.locator('#tools').isVisible());assert.equal(await result.textContent(),'');
   await p.evaluate(()=>{openPanel('page-evidence');pageEvidenceUpdate(inPanel)});
   request=await start();await p.evaluate(()=>{browserUpdate({...state,translation_document:{...doc,navigation:9}});browserUpdate({...state,translation_document:doc})});
   await reply(request,'same');assert.equal(await result.textContent(),'');assert(await p.locator('#page-evidence').isHidden());
   await p.evaluate(()=>{openPanel('page-evidence');pageEvidenceUpdate(inPanel)});await done();
   await p.evaluate(()=>browserUpdate({...state,translation_document:{...doc,view:4}}));assert.equal(await result.textContent(),'');
  });
  await check('literal changed runs, accessible explicit bookmark notice',async({p,done,result,notice,commands})=>{
   const saved='Цена <b> 12 USD 🧀 : 40 шт.',current='Цена <b> 19 USD 🧀 : 50 шт.';
   assert.equal((await commands()).length,0);
   await done(saved,current);
   assert.deepEqual(await result.locator('pre').allTextContents(),[saved,current]);assert.equal(await result.locator('b').count(),0);
   assert.deepEqual(await result.locator('pre').nth(0).locator('mark').allTextContents(),['2','4']);
   assert.deepEqual(await result.locator('pre').nth(1).locator('mark').allTextContents(),['9','5']);
   assert.match(await result.getAttribute('aria-label')||'',lang==='en'?/omparison/:/равнени/);
   assert.match(await notice.textContent(),lang==='en'?/bookmark.*selected text/i:/закладк.*выделенный текст/i);
   assert.equal(await notice.getAttribute('role'),'status');assert.equal((await commands()).length,1);
  });
  await check('bounded long diff, intact Unicode and empty side',async({p,start,reply,result})=>{
   await p.evaluate(()=>{row.kind='snapshot';pageEvidenceUpdate(inPanel)});
   const r=await start(),saved='🧀'+'x'.repeat(32000)+'🧡',current='🧪'+'y'.repeat(32000)+'🧊';
   await reply(r,'different',{saved,current});
   assert.deepEqual(await result.locator('pre').allTextContents(),[saved,current]);
   assert.equal(await result.locator('mark').count(),2);assert.match(await result.textContent(),lang==='en'?/block/i:/блок/i);
   await p.evaluate(()=>pageEvidenceUpdate(inPanel));
   const q=await start();await reply(q,'different',{saved:'',current:'🧀'});
   assert.deepEqual(await result.locator('pre').allTextContents(),['','🧀']);assert.deepEqual(await result.locator('mark').allTextContents(),['🧀']);
  });
  await check('native context loss cannot be reversed by returning to A',async({p,start,reply,result,commands})=>{
   const request=await start();
   await p.evaluate(()=>{pageEvidenceUpdate({...onPage,context:'other'});pageEvidenceUpdate(onPage)});
   await reply(request,'different',{saved:'OLD',current:'LATE'});assert.equal(await result.textContent(),'');
   assert(await p.locator('#page-evidence').isHidden());assert.equal((await commands()).length,1);
  });
  await check('cancel and source removal leave no old comparison content',async({p,done,result,commands})=>{
   await done();
   await p.evaluate(()=>pageEvidenceUpdate({...inPanel,offer:{token:'22',text:'test',source:row.source,operation:{kind:'quote'}}}));
   await p.locator('[data-evidence=cancel-preview]').click();
   assert.deepEqual((await commands()).at(-1),{kind:'cancel',token:'22'});assert.equal(await result.textContent(),'');
   await p.evaluate(()=>pageEvidenceUpdate(inPanel));await done();
   await p.evaluate(()=>pageEvidenceUpdate({...inPanel,entries:[]}));assert.equal(await result.textContent(),'');
  });
  await check('only the explicitly removed annotation loses its draft after durable acknowledgement',async({p,commands})=>{
   await p.evaluate(()=>{window.other={...row,id:13};window.both={...inPanel,entries:[row,other]};pageEvidenceUpdate(both)});
   const card=id=>p.locator('[data-evidence-id="'+id+'"]'),drafts=()=>p.evaluate(()=>windowCloseDrafts()&16);
   const requestRemove=async id=>{
    const button=card(id).locator('[data-evidence=remove-entry]');
    await button.click();await button.click();
    const command=(await commands()).at(-1);
    assert.deepEqual(command,{kind:'remove',scope:'42:0',request:command.request,id});return command.request;
   };
   const receipt=(request,status,removed)=>p.evaluate(x=>pageEvidenceReply(x),{request,status,removed});
   await card(12).locator('textarea').fill('first pending');
   await card(13).locator('textarea').fill('second pending');
   // An empty payload off-panel is not an authoritative deletion.
   await p.evaluate(()=>{openPanel(null);pageEvidenceUpdate(onPage);openPanel('page-evidence');pageEvidenceUpdate(both)});
   assert.equal(await card(12).locator('textarea').inputValue(),'first pending');
   const first=await requestRemove(12),target={scope:'42:0',id:12};
   await receipt(first,'save'); // durable write was rejected
   assert.equal(await card(12).locator('textarea').inputValue(),'first pending');
   const retry=await requestRemove(12);
   await receipt(first,'saved',target);
   await receipt(retry,'saved',{scope:'42:1',id:12});
   await receipt(retry,'saved',{scope:'42:0',id:13});
   await receipt(retry,'saved'); // no receipt
   assert.equal(await card(12).locator('textarea').inputValue(),'first pending');
   assert(await card(12).locator('[data-evidence=remove-entry]').isDisabled(),'unrelated replies cannot settle this removal');
   await receipt(retry,'saved',target);
   await p.evaluate(()=>pageEvidenceUpdate({...inPanel,entries:[other]}));
   assert.equal(await card(12).count(),0);
   assert.equal(await card(13).locator('textarea').inputValue(),'second pending');assert.equal(await drafts(),16);
   const second=await requestRemove(13);
   await receipt(second,'saved',{scope:'42:0',id:13});
   await p.evaluate(()=>pageEvidenceUpdate({...inPanel,entries:[]}));
   assert.equal(await drafts(),0,'no inaccessible note should remain in the window close review');
  });
  await check('request matching, same and private resets',async({p,start,reply,result,notice,commands})=>{
   const request=await start();await reply(request+2,'different',{saved:'LATE',current:'LATE!'});assert.equal(await result.textContent(),'');
   await reply(request,'same');assert.match(await result.textContent(),lang==='en'?/match/:/совпада/);assert.equal(await result.locator('mark').count(),0);
   await p.evaluate(()=>pageEvidenceUpdate({...inPanel,private_mode:true,scope:'private',entries:[]}));
   assert.equal(await result.textContent(),'');assert.equal(await notice.textContent(),'');assert.equal((await commands()).length,1);
  });
 }}finally{await browser.close()}
 if(failures)process.exitCode=1;
})().catch(e=>{console.error(e);process.exit(1)});
