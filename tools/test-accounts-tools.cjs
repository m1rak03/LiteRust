const {chromium}=require('playwright'), assert=require('node:assert/strict'), fs=require('node:fs');
(async()=>{const browser=await chromium.launch({headless:true});try{
const page=await browser.newPage({viewport:{width:1280,height:800}}), errors=[];page.on('pageerror',e=>errors.push(e.message));
await page.setContent(fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8')));
await page.evaluate(()=>{window.sent=[];window.ipc={postMessage:v=>sent.push(JSON.parse(v))};});
fs.mkdirSync('audit-logs/screenshots',{recursive:true});
const state={tabs:[{id:1,title:'Первая'},{id:2,title:'<img src=x onerror=alert(1)>'}],active:0,live_ids:[1],print_source:'1:0:1:1:1',url:'',appearance:{design:29,theme:329},background_style:{mode:2,color_a:0x123456,color_b:0xabcdef,angle:90},account_prompt_always:true};
await page.evaluate(s=>window.browserUpdate(s),state);
await page.locator('#profile-account').click();assert(await page.locator('#accounts').isVisible());assert(await page.locator('#account-always').isChecked());await page.locator('[data-account=yandex]').click();assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'open_account',provider:'yandex'});
await page.evaluate(()=>{window.openPanel('tools');window.notesUpdate({reset:true,removed:[],select:1,changes:[{id:1,title:'',body:'Моя заметка',edited_at:0}]});});assert.equal(await page.locator('#tool-notes').inputValue(),'Моя заметка');assert.equal(await page.locator('#tools-tabs img').count(),0);
await page.locator('#tool-notes').fill('Черновик');await page.evaluate(s=>window.browserUpdate(s),state);assert.equal(await page.locator('#tool-notes').inputValue(),'Черновик');assert.deepEqual(await page.evaluate(()=>sent.filter(message=>message.action==='note_edit').at(-1)),{action:'note_edit',id:1,edit:{kind:'body',value:'Черновик'}});
await page.locator('#tabs-search').fill('первая');assert.equal(await page.locator('#tools-tabs button').count(),1);
await page.locator('#calc-a').fill('12');await page.locator('#calc-op').selectOption('×');await page.locator('#calc-b').fill('3');assert.equal(await page.locator('#calc-result').textContent(),'36');await page.locator('#calc-op').selectOption('÷');await page.locator('#calc-b').fill('0');assert.equal(await page.locator('#calc-result').textContent(),'Нет конечного результата');
await page.evaluate(s=>window.browserUpdate({...s,tabs:[{id:1,title:'Рабочее пространство'},{id:2,title:'Документация'}],appearance:{design:5,theme:10}}),state);await page.locator('#tabs-search').fill('');await page.screenshot({path:'audit-logs/screenshots/tools.png'});
await page.evaluate(()=>window.openPanel('settings'));await page.locator('[data-settings-category=all]').click();await page.locator('#bg-save').click();assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'set_background_style',value:state.background_style});
await page.locator('#medical-site').click();assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'navigate',value:'https://lkmr.egisz.rosminzdrav.ru/'});
await page.evaluate(()=>window.openPanel('appearance'));await page.locator('#appearance details').filter({has:page.locator('#theme-filter')}).locator('summary').click();await page.locator('#theme-search').fill('Рубин');assert.equal(await page.locator('.theme-choice:visible').count(),5);await page.locator('#theme-search').fill('');await page.locator('#appearance').evaluate(e=>e.scrollTop=0);await page.screenshot({path:'audit-logs/screenshots/appearance.png'});
await page.evaluate(()=>window.openPanel('accounts'));await page.screenshot({path:'audit-logs/screenshots/accounts.png'});
for(const name of ['tools','accounts','settings']){await page.evaluate(n=>window.openPanel(n),name);await page.setViewportSize({width:690,height:600});assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));}
// Print settings belong to the exact document that was displayed when the panel opened.
const printFailures=[];
for(const [name,overrides] of [
  ['different active tab',{active:1,print_source:'1:0:2:2:1'}],
  ['same-tab navigation',{print_source:'1:0:1:1:2'}],
  ['page view recreated',{print_source:'1:0:1:3:1'}],
  ['different window instance with reused tab identity',{print_source:'2:0:1:1:1'}],
  ['different workspace with reused tab identity',{print_source:'1:2:1:1:1'}],
  ['page becomes busy',{print_source:null}]
]){
  await page.evaluate(s=>{window.browserUpdate(s);window.openPanel('print');},state);
  await page.locator('#print-header').fill('Draft for first page');
  await page.evaluate(s=>window.browserUpdate(s),{...state,...overrides});
  const result=await page.evaluate(()=>{
    const start=sent.length,n=document.getElementById('print-native'),p=document.getElementById('print-pdf');
    const disabled=n.disabled&&p.disabled;n.click();p.click();
    return {disabled,printed:sent.slice(start).some(m=>m.action==='print_native'||m.action==='print_pdf')};
  });
  if(!result.disabled||result.printed)printFailures.push({name,...result});
}
await page.evaluate(s=>{window.browserUpdate({...s,service_panel:'settings',settings_tab:true,live_ids:[],print_source:null});window.openPanel('print');},state);
if(!await page.locator('#print-native').isDisabled()||!await page.locator('#print-pdf').isDisabled())printFailures.push({name:'toolbar-only service tab'});
assert.deepEqual(printFailures,[],'Print commands must not target a missing or replaced document');
assert(await page.locator('#print-source-status').isVisible());
assert((await page.locator('#print-source-status').innerText()).includes('заново'));
await page.evaluate(s=>{window.browserUpdate(s);window.openPanel('print');window.browserUpdate({...s,active:1,print_source:'1:0:2:2:1'});window.browserUpdate(s);},state);
assert(await page.locator('#print-pdf').isDisabled(),'switching back must not silently re-arm an invalidated print job');
await page.evaluate(()=>window.openPanel('print'));
assert(await page.locator('#print-source-status').isHidden());
await page.locator('#print-header').fill('Draft after reopen');
await page.evaluate(s=>window.browserUpdate({...s,maximized:true}),state);
assert.equal(await page.locator('#print-header').inputValue(),'Draft after reopen');
await page.locator('#print-native').click();
assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'print_native',source:state.print_source});
await page.evaluate(()=>window.openPanel('tools'));
await page.locator('#tool-print').click();
await page.locator('#print-header').fill('Header');
await page.locator('#print-footer').fill('Footer');
await page.locator('#pdf-orientation').selectOption('landscape');
await page.locator('#pdf-scale').fill('201');
await page.locator('#print-pdf').click();
assert(await page.locator('#print').isVisible());
await page.locator('#pdf-scale').fill('90');
await page.locator('#pdf-margin').fill('15');
await page.locator('#print-pdf').click();
assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'print_pdf',source:state.print_source,header:'Header',footer:'Footer',captions:true,backgrounds:false,layout:{paper:'a4',landscape:true,scale_percent:90,margin_mm:15}});
assert.deepEqual(errors,[]);console.log('PASS: account choices, startup preference, safe tab search, note drafts, calculator, gradient command, TLS navigation, theme search, responsive panels; print source identity, invalidation/reopen, service-page rejection, valid preview and PDF payload');
}finally{await browser.close();}})().catch(e=>{console.error(e);process.exit(1)});
