// Browser-owned panel, not a website script. Literal compare remains explicit.
const fs=require('fs'),assert=require('node:assert/strict'),{chromium}=require('playwright');
(async()=>{const b=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});try{
 for(const language of ['ru','en']){
  const p=await b.newPage({viewport:{width:390,height:700}});
  await p.setContent('<button id=q></button><button id=badge></button><main id=root></main>');
  await p.addScriptTag({content:fs.readFileSync('ui/page-evidence-panel.js','utf8')});
  await p.evaluate(language=>{
   window.sent=[];window.panels=[];window.control=LiteRustPageEvidence.mount(root,{quick:q,badge,language,send:(a,o)=>sent.push(o.command),openPanel:n=>panels.push(n)});
   window.row={id:7,kind:'live_bookmark',source:'https://news.example.invalid/story',literal:'Цена 40 €',reopenable:true,revisit_allowed:true,revisit_enabled:false,mark:null};
   window.fixture={scope:'1:7',private_mode:false,supported:true,entries:[row],can_capture:true};control.update(fixture)
  },language);
  assert.equal(await p.locator('[data-evidence=revisit-toggle]').count(),1);
  const toggle=p.locator('[data-evidence=revisit-toggle]');
  assert.equal(await toggle.getAttribute('aria-pressed'),'false');assert.equal(await p.locator('#badge').isVisible(),false);
  await toggle.click();assert.deepEqual(await p.evaluate(()=>sent[0]),{kind:'set_revisit',request:1,scope:'1:7',id:7,previous:false,enabled:true});
  assert.equal(await toggle.getAttribute('aria-pressed'),'false');
  await p.evaluate(()=>{control.reply({request:1,status:'saved'});control.update({...fixture,revisit_badge:'missing',entries:[{...row,revisit_enabled:true,mark:false}]})});
  assert.equal(await toggle.getAttribute('aria-pressed'),'true');assert(await p.locator('#badge').isVisible());
  await p.locator('#badge').click();assert.deepEqual(await p.evaluate(()=>panels),['page-evidence']);assert.equal(await p.evaluate(()=>sent.length),1);
  assert(await p.locator('[data-evidence=prepare-compare]').isEnabled());
  // Native marks can refresh independently of a local annotation draft.
  const note=p.locator('textarea');await note.fill('local draft');await note.focus();
  await note.evaluate(n=>n.setSelectionRange(2,7,'backward'));
  await p.evaluate(()=>control.update({...fixture,revisit_badge:'present',entries:[{...row,revisit_enabled:true,mark:true}]}));
  assert.equal(await note.inputValue(),'local draft');
  assert.equal(await note.evaluate(n=>n===document.activeElement),true,'mark refresh keeps annotation focus');
  assert.deepEqual(await note.evaluate(n=>[n.selectionStart,n.selectionEnd,n.selectionDirection]),[2,7,'backward']);
  await p.evaluate(()=>control.update({...fixture,entries:[row],scope:'foreign'}));
  assert.equal(await note.inputValue(),'');
  assert.equal(await note.evaluate(n=>n===document.activeElement),false,'scope replacement never transfers focus');

  await p.evaluate(()=>control.update({...fixture,entries:[{...row,revisit_allowed:false}]}));
  assert.equal(await p.locator('[data-evidence=revisit-toggle]').count(),0);
  await p.evaluate(()=>control.update({...fixture,private_mode:true,revisit_badge:'missing',entries:[]}));
  assert.equal(await p.locator('#badge').isVisible(),false);assert.equal(await p.locator('[data-evidence=revisit-toggle]').count(),0);
  await p.close();console.log('PASS '+language+' default off, explicit durable ack, no implicit compare, changed/unknown badge, unavailable/private gating');
 }
}finally{await b.close()}})().catch(e=>{console.error(e);process.exitCode=1});
