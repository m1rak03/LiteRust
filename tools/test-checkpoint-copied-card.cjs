'use strict';
// Browser rendering only; no native host/receipt is emulated as verified.
const fs=require('fs'),assert=require('node:assert/strict'),{chromium}=require('playwright');
const file=n=>fs.readFileSync(n,'utf8');
const markup=file('ui/toolbar.html').replace('/* CHECKPOINT_SCRIPT */',()=>file('ui/task-checkpoint.js'))
 .replace('/* CHECKPOINT_CSS */',()=>file('ui/task-checkpoint.css')).replace('/* APPEARANCE_SCRIPT */',()=>file('ui/appearance.js'));
(async()=>{const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});try{
 for(const lang of ['en','ru']){
   const p=await browser.newPage({viewport:{width:690,height:700}}),errors=[],network=[];
   p.on('pageerror',e=>errors.push(String(e)));p.on('request',r=>network.push(r.url()));
   await p.addInitScript(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
   await p.goto('about:blank');await p.setContent(markup.replace('<html lang="ru"','<html lang="'+lang+'"'));
   const card={key:'copy:1:2:3:4:1',source_workspace:7,why:null,notes:'Selected <img src=x onerror=alert(1)> literal\nLine'};
   await p.evaluate(c=>{window.base={...state,tabs:[{id:3,title:'Copied'}],active:0,url:'https://paper.test/',private_mode:false,current_workspace:0,current_profile:'main',loading:false};browserUpdate({...base,checkpoint_copied_context:c})},card);
   const chip=p.locator('#checkpoint-return-chip'),root=p.locator('#checkpoint-return-card');
   await chip.click();assert(await root.isVisible());
   assert((await root.textContent()).includes(card.notes));assert.equal(await root.locator('img,a,iframe,button').count(),0);
   assert.match(await root.textContent(),lang==='en'?/Temporary copy.*Not saved/i:/Временная копия.*Не сохранена/i);
   const normal={key:'normal',why:'Ordinary reason',notes:'Ordinary notes',observed_at:1,refreshable:true};
   await p.evaluate(({c,n})=>browserUpdate({...base,checkpoint_copied_context:c,checkpoint_return:n}),{c:card,n:normal});
   assert.match(await root.textContent(),/Ordinary reason/);assert.doesNotMatch(await root.textContent(),/Selected/);
   assert.equal(await root.locator('button').count(),1);
   await p.evaluate(c=>browserUpdate({...base,private_mode:true,checkpoint_copied_context:c}),card);
   assert(await chip.isHidden());assert.equal(await root.textContent(),'');
   for(const bad of [{...card,why:'x'.repeat(513)},{...card,notes:null},{...card,source_workspace:0}]){
     await p.evaluate(c=>browserUpdate({...base,checkpoint_copied_context:c}),bad);
     assert(await chip.isHidden());assert.equal(await root.textContent(),'');
   }
   await p.evaluate(c=>browserUpdate({...base,checkpoint_copied_context:c}),card);assert(!(await chip.isHidden()));
   await p.evaluate(()=>browserUpdate(base));assert(await chip.isHidden());assert.equal(await root.textContent(),'');
   assert.deepEqual(await p.evaluate(()=>sent.filter(x=>x.action==='checkpoint_refresh'||x.action.startsWith('checkpoint_copy_'))),[]);
   assert.deepEqual(errors,[]);assert.deepEqual(network,[]);console.log('PASS temporary copied card, text only, occupied priority, private/invalid/reset',lang);
   await p.close();
 }
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1});
