'use strict';
const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
const src=fs.readFileSync('ui/page-evidence-panel.js','utf8');
(async()=>{
 const b=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});
 try{for(const language of ['ru','en']){
  const p=await b.newPage(),network=[];p.on('request',r=>network.push(r.url()));
  await p.setContent('<button id="quick"></button><main id="root"></main>');await p.addScriptTag({content:src});
  await p.evaluate(language=>{
   window.events=[];
   window.control=LiteRustPageEvidence.mount(root,{language,quick,send:(action,msg)=>events.push([action,msg.command]),openPanel:()=>{}});
   window.row={kind:'quote',id:7,source:'https://quote.invalid/story',literal:'A saved quotation',reopenable:true};
   window.state={scope:'4:0',context:null,can_capture:false,supported:true,busy:false,private_mode:false,entries:[row]};
   control.update(state);
  },language);
  const btn=p.locator('[data-evidence=reopen-quote]');
  assert.equal(await p.evaluate(()=>events.length),0,'mount/update must not open or capture anything');
  assert.equal(await btn.count(),1,'a saved exact quote offers an explicit open-and-locate action');
  await btn.focus();await p.keyboard.press('Enter');
  let cmd=await p.evaluate(()=>events[0]);
  assert.deepEqual(cmd,['page_evidence',{kind:'reopen_quote',request:1,scope:'4:0',id:7}],'only canonical local record id and panel scope go to native host');
  await p.evaluate(()=>control.reply({request:1,status:'quote_missing'}));
  assert.match(await p.locator('[data-evidence=notice]').innerText(),/Ctrl\+F/);
  await btn.click();
  await p.evaluate(()=>control.reply({request:2,status:'candidate_prefix'}));
  const tip=await p.locator('[data-evidence=notice]').innerText();
  assert.match(tip,language==='ru'?/не подтверждена/:/not confirmed/);
  assert.match(tip,language==='ru'?/первые три слова/:/first three saved words/);assert.match(tip,/Ctrl\+F/);
  for(const kind of ['quote','live_bookmark','snapshot']){
    await p.evaluate(kind=>control.update({...state,entries:[{...row,kind,reopenable:false}]}),kind);
    assert.equal(await btn.count(),0,'never offer an automatic route without native permission');
    if(kind!=='snapshot')assert.match(await p.locator('article').innerText(),/Ctrl\+F/);
  }
  await p.evaluate(()=>control.update({...state,private_mode:true}));
  assert.equal(await btn.count(),0);assert.equal((await p.evaluate(()=>events)).length,2);assert.deepEqual(network,[]);
  console.log('PASS '+language+' explicit local route, no URL/literal IPC, manual fallback and no network on render');await p.close();
 }}finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
