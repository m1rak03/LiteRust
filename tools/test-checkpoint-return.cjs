'use strict';
const fs=require('fs'),assert=require('assert/strict'),{chromium}=require('playwright');
const markup=fs.readFileSync('ui/toolbar.html','utf8').replace('/* CHECKPOINT_SCRIPT */',()=>fs.readFileSync('ui/task-checkpoint.js','utf8')).replace('/* APPEARANCE_SCRIPT */',()=>fs.readFileSync('ui/appearance.js','utf8'));
(async()=>{const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});try{
 for(const [lang,width] of [['en',900],['ru',690]]){
  const p=await browser.newPage({viewport:{width,height:720}}),network=[],errors=[];
  p.on('request',r=>network.push(r.url()));p.on('pageerror',e=>errors.push(String(e)));
  await p.addInitScript(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
  await p.goto('about:blank');await p.setContent(markup.replace('<html lang="ru"','<html lang="'+lang+'"'));
  const chip=p.locator('#checkpoint-return-chip'),panel=p.locator('#checkpoint-return-card');
  assert.equal(await chip.count(),1,'actual toolbar has return entry point'); assert(await chip.isHidden());
  const ctx={key:'12:4:8:2:17:1',why:'Check <img src=bad>',notes:'Only this workspace',observed_at:1721858400,refreshable:true};
  await p.evaluate(c=>{window.base={...state,tabs:[{id:8,title:'Paper'}],active:0,url:'https://paper.test/',private_mode:false,current_workspace:4};browserUpdate({...base,checkpoint_return:c})},ctx);
  await chip.click();assert(await panel.isVisible());assert.match(await panel.innerText(),/Only this workspace/);
  assert.match(await panel.innerText(),lang==='en'?/freshness.*unknown/i:/актуальность.*неизвестна/i);assert.equal(await panel.locator('img,a,iframe').count(),0);
  assert.match(await panel.innerText(),lang==='en'?/last observed/i:/последнее наблюдение/i);
  assert.equal(await p.evaluate(()=>sent.filter(x=>x.action==='checkpoint_refresh').length),0);
  const btn=panel.getByRole('button');await btn.click();assert.deepEqual(await p.evaluate(()=>sent.filter(x=>x.action==='checkpoint_refresh')),[{action:'checkpoint_refresh',key:ctx.key}]);
  await p.evaluate(c=>browserUpdate({...base,checkpoint_return:{...c,observed_at:null,refreshable:false}}),ctx);
  assert(await btn.isDisabled());assert.match(await panel.innerText(),lang==='en'?/not recorded/i:/не зафиксировано/i);
  await p.evaluate(()=>{window.oldButton=document.querySelector('#checkpoint-return-card button');browserUpdate({...base,private_mode:true,checkpoint_return:null});oldButton.click()});
  assert(await chip.isHidden());assert.equal(await panel.textContent(),'');assert.equal(await p.evaluate(()=>sent.filter(x=>x.action==='checkpoint_refresh').length),1);
  await p.evaluate(()=>{
    browserUpdate({...base,checkpoint_return:null});
    workCenterUpdate({private_mode:false,context_key:'12:4',preview_key:'1',active_tabs:[],entries:[{id:11,workspace:4,why:'Workspace A private reason',notes:'note',tabs:[{url:'https://paper.test/',title:'A',address_shortened:false}],active:0}],items:[],now:40});
    window.openPanel('work-center');document.getElementById('checkpoint-view').click();
  });
  await p.locator('[data-ck-focus=detail-11]').click();
  await p.locator('[data-ck-focus=return-11-0]').click();
  assert.deepEqual(await p.evaluate(()=>sent.filter(c=>c.action==='checkpoint_return_tab')),[{action:'checkpoint_return_tab',id:11,tab_index:0,context_key:'12:4'}]);
  await p.evaluate(()=>{window.openPanel(null);browserUpdate({...base,current_workspace:7});window.openPanel('work-center');});
  assert.doesNotMatch(await p.locator('#checkpoint-root').textContent(),/Workspace A private reason/,'old work-center snapshot erased before new host payload');
  assert.deepEqual(network,[]);assert.deepEqual(errors,[]);console.log('PASS localized real toolbar; explicit single refresh; unknown freshness, safe literals, private/reset',lang,width);
  await p.close();
 }
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1});
