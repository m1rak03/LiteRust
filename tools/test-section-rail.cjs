'use strict';
const fs=require('node:fs'),assert=require('node:assert/strict'),{chromium}=require('playwright');
const railScript=fs.readFileSync('ui/section-rail.js','utf8');
(async()=>{const br=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE});try{
for (const lang of ['ru','en']) for (const width of [320,390,900]){
 const page=await br.newPage({viewport:{width,height:600}});
 const html=fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'))
   .replace('/* HEADING_CONTROL_SCRIPT */ null',fs.readFileSync('ui/split-heading-control.js','utf8'))
   .replace('/* SECTION_RAIL_SCRIPT */ null',railScript);
 await page.setContent(html);
 const state=(revision,status,rail)=>page.evaluate(({lang,revision,status,rail})=>{
   document.documentElement.lang=lang;window.sent??=[];window.ipc={postMessage:m=>sent.push(JSON.parse(m))};
   browserUpdate({tabs:[{id:1,title:'A'},{id:2,title:'B'}],active:0,live_ids:[1,2],split:{panes:[1,2],focus:'first',axis:'horizontal',percent:50,urls:['https://a.invalid','https://b.invalid']},heading_sync:{revision,status,rail}});
 },{lang,revision,status,rail});
 const btn=page.locator('[data-section-toggle]'),pad=page.locator('[data-section-pad]'),last=()=>page.evaluate(()=>sent.filter(x=>x.action==='heading_sync').at(-1)?.operation),n=()=>page.evaluate(()=>sent.filter(x=>x.action==='heading_sync').length);
 await state('1','off',false);assert(!await btn.isVisible());await state('2','on',false);await btn.click();assert.deepEqual(await last(),{kind:'rail',revision:'2',enabled:true});assert(!await pad.isVisible());
 await state('3','on',true);assert(await pad.isVisible());assert(await page.locator('[data-section-help]').isVisible());assert.match(await pad.innerText(),lang==='en'?/Read sections together/:/По разделам вместе/);
 const fit=await page.locator('#split-view').evaluate(el=>[...el.querySelectorAll('button,input,select,[data-section-help],[data-section-pad]')].filter(x=>x.getClientRects().length).every(x=>{let r=x.getBoundingClientRect();return r.width>0&&r.left>=0&&r.right<=innerWidth&&r.bottom<=173}));if(!fit)console.log(await page.locator('#split-view').evaluate(el=>[...el.querySelectorAll('button,input,select,[data-section-help],[data-section-pad]')].filter(x=>x.getClientRects().length).map(x=>[x.id||Object.keys(x.dataset)[0],...['x','y','width','height'].map(k=>x.getBoundingClientRect()[k])])));assert(fit,lang+'/'+width);
 let m=await n();await pad.click();assert.equal(await n(),m);await pad.focus();await pad.hover();await pad.evaluate(x=>x.dispatchEvent(new WheelEvent('wheel',{deltaY:100,bubbles:true})));assert.equal(await n(),m);
 await page.mouse.wheel(0,120);await page.waitForFunction(()=>sent.at(-1)?.operation?.kind==='step');assert.deepEqual(await last(),{kind:'step',revision:'3',direction:'next'});
 await page.keyboard.press('ArrowDown');assert.equal(await n(),m+1);
 for(let j=0;j<3;j++){await page.waitForTimeout(125);await page.mouse.wheel(0,110)}await page.waitForTimeout(35);assert.equal(await n(),m+1);
 await page.waitForTimeout(360);await page.keyboard.press('Control+ArrowUp');assert.equal(await n(),m+1);await page.keyboard.press('ArrowUp');assert.deepEqual(await last(),{kind:'step',revision:'3',direction:'previous'});
 await state('4','off',false);assert(!await pad.isVisible());assert(await page.locator('.split-addresses').isVisible());
 await state('3','on',true);assert(!await pad.isVisible());await page.close();
}
console.log('PASS: integrated RU/EN rail at 320/390/900: explicit opt-in, visible scope, focused wheel, keyboard, synthetic rejection, stale revisions, rate limit and restored addresses.');
}finally{await br.close();}})().catch(e=>{console.error(e);process.exitCode=1});
