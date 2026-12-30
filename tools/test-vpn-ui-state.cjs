'use strict';
// Exercise the real host-rendered toolbar using synthetic snapshots and IPC only.
const assert=require('node:assert/strict');
const {chromium}=require('playwright');
const {execFileSync}=require('node:child_process');
const fixture=require('./rust-fixture.cjs');
const base={tabs:[{id:1,title:'Example'}],active:0,live_ids:[1],url:'https://example.test/',
  current_profile:'main',current_workspace:0,private_mode:false,
  vpn_nodes:['Example server'],vpn_details:['Example transport'],vpn_selected:0};
const active={...base,vpn_enabled:true,vpn_system_scope:true,vpn_running:true,vpn_system_running:true,
  vpn_probe:'SYNTHETIC_PROBE_OK'};
const fakeDraft='trojan://synthetic-not-a-credential@example.test:443';
async function update(page,patch){await page.evaluate(value=>window.browserUpdate({...state,...value}),patch);}
async function show(page,value){await update(page,value);await page.locator('#vpn-toolbar').click();}
async function tunnelIndicator(page){
  await show(page,active);
  const indicator=page.locator('#vpn-toolbar');
  const english=await page.locator('html').getAttribute('lang')==='en';
  assert(await indicator.evaluate(el=>el.classList.contains('active')));
  assert.equal(await indicator.getAttribute('title'),english?'VPN is on':'VPN включён');
  // A local engine process can still be running even when its system tunnel stops.
  await update(page,{vpn_system_running:false});
  assert(!(await indicator.evaluate(el=>el.classList.contains('active'))),'toolbar must not claim active TUN when only the browser engine runs');
  assert.equal(await indicator.getAttribute('title'),english?'VPN stopped':'VPN остановлен');
  // Browser-only proxy mode does not require the system tunnel.
  await update(page,{vpn_system_scope:false});
  assert(await indicator.evaluate(el=>el.classList.contains('active')));
  await update(page,{vpn_enabled:false});
  assert(!(await indicator.evaluate(el=>el.classList.contains('active'))),'turning the route off must not leave the active indicator on');
  assert.equal(await indicator.getAttribute('title'),english?'VPN is off':'VPN выключен');
}
async function tunnelProbe(page){
  await show(page,active);
  const result=page.locator('#vpn-probe-result'),probe=page.locator('#vpn-probe');
  const english=await page.locator('html').getAttribute('lang')==='en';
  assert(await probe.isEnabled());
  assert.equal(await result.textContent(),active.vpn_probe);
  await update(page,{vpn_system_running:false});
  assert(await probe.isDisabled(),'failed tunnel cannot run a probe');
  assert.notEqual(await result.textContent(),active.vpn_probe,'a stopped tunnel must not show a previous successful probe as its current status');
  assert.equal(await result.textContent(),english?'VPN stopped':'VPN остановился');
  // Explicitly turning the route off must not display an old success either.
  await update(page,{vpn_running:false,vpn_enabled:false,vpn_system_scope:false});
  assert.notEqual(await result.textContent(),active.vpn_probe);
  // A newly reported browser-only result should be visible when the route is active again.
  await update(page,{vpn_enabled:true,vpn_running:true,vpn_system_scope:false,vpn_system_running:false,vpn_probe:'NEW_SYNTHETIC_RESULT'});
  assert(await probe.isEnabled());
  assert.equal(await result.textContent(),'NEW_SYNTHETIC_RESULT');
}
async function secretDraftInvalidation(page,blocked){
  await show(page,base);
  const open=page.locator('#vpn-open-import'),dialog=page.locator('#vpn-import-dialog'),field=page.locator('#vpn-key');
  await open.click();
  await field.fill(fakeDraft);
  assert(await dialog.isVisible());
  // Native propagates these shared states when another window changes the vault.
  await update(page,blocked);
  const actual={openDisabled:await open.isDisabled(),hidden:await dialog.isHidden(),empty:await field.inputValue()==='',
    released:await page.locator('.vpn-connection').evaluate(el=>!el.inert),
    safeFocus:await dialog.evaluate(el=>!el.contains(document.activeElement))};
  console.log('blocked '+JSON.stringify(blocked)+' '+JSON.stringify(actual));
  assert.deepEqual(actual,{openDisabled:true,hidden:true,empty:true,released:true,safeFocus:true},
    'an invalid import draft must be cleared and closed immediately, without trapping focus');
  assert.equal(await page.evaluate(()=>sent.filter(c=>c.action==='vpn_import').length),0);
  await update(page,{vpn_enabled:false,vpn_running:false,vpn_importing:false,private_mode:false});
  assert(await open.isEnabled());
  await open.click();
  assert.equal(await field.inputValue(),'','reopening must not restore the retired secret');
}
// A rejected native save may only show a notice: unchanged snapshots are deduplicated.
async function savedScope(page){
  await show(page,{...base,vpn_enabled:false,vpn_running:false,vpn_system_scope:false});
  const scope=page.locator('#vpn-scope');
  for(const [from,to] of [['browser','system'],['system','browser']]){
    await scope.selectOption(to);
    assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'vpn_scope',system:to==='system'});
    assert.equal(await scope.inputValue(),from,'an unacknowledged write must not appear saved');
    await update(page,{vpn_system_scope:to==='system'});
    assert.equal(await scope.inputValue(),to,'a committed scope must render from the host');
  }
  await update(page,{vpn_enabled:true,vpn_running:true});
  page.once('dialog',dialog=>dialog.accept());
  await scope.selectOption('system');
  assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'vpn_apply',enabled:true,system:true,selected:0});
  assert.equal(await scope.inputValue(),'browser','a confirmed restart may still be rejected by the host');
}
async function availableDraft(page){
  await show(page,base);
  const field=page.locator('#vpn-key');
  await page.locator('#vpn-open-import').click();
  await field.fill(fakeDraft);
  await update(page,{loading:true});
  assert.equal(await field.inputValue(),fakeDraft,'an unrelated update must not erase a valid draft');
  await page.locator('#vpn-input-kind').selectOption('keys');
  await page.locator('#vpn-import').click();
  const messages=await page.evaluate(()=>sent.filter(c=>c.action==='vpn_import'));
  assert.deepEqual(messages,[{action:'vpn_import',value:fakeDraft,kind:'keys'}]);
  assert.equal(await field.inputValue(),'');
  assert(await page.locator('#vpn-import-dialog').isHidden());
}
// Import and select a second inert profile while WebView2 stays on its current browser-only proxy.
async function hotSwitch(page){
  await show(page,{...base,vpn_enabled:true,vpn_running:true,vpn_system_scope:false});
  assert(await page.locator('#vpn-open-import').isEnabled(),'active browser-only route may add a key');
  await page.locator('#vpn-open-import').click();
  await page.locator('#vpn-key').fill(fakeDraft);
  await page.locator('#vpn-input-kind').selectOption('keys');
  await page.locator('#vpn-import').click();
  assert.equal(await page.locator('#vpn-key').inputValue(),'');
  assert.deepEqual(await page.evaluate(()=>sent.filter(c=>c.action==='vpn_import')),[{action:'vpn_import',value:fakeDraft,kind:'keys',active_server:0}]);
  await update(page,{vpn_nodes:['A','B'],vpn_details:['fixture','fixture'],vpn_selected:0});
  await page.locator('#vpn-server-list [data-index="1"]').click();
  const prompts=[];page.on('dialog',async d=>{prompts.push(d.message());await d.accept();});
  await page.locator('#vpn-power').click();
  assert.deepEqual(await page.evaluate(()=>sent.filter(c=>c.action==='vpn_apply')),[{action:'vpn_apply',enabled:true,system:false,selected:1}]);
  assert.equal(prompts.length,0,'switching browser-only key must not ask for app restart');
  await page.locator('#vpn-open-import').click();await page.locator('#vpn-key').fill(fakeDraft);
  await update(page,{vpn_selected:1});
  assert(await page.locator('#vpn-import-dialog').isHidden(),'peer switching the active route must invalidate a pending subscription draft');
  assert.equal(await page.locator('#vpn-key').inputValue(),'');await page.locator('#vpn-power').click();
  assert.equal(prompts.length,1,'disabling the browser proxy still explicitly confirms restart');
}
async function main(){
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  let failed=0;
  try {
    for(const language of ['ru','en']){
      const html=process.env.LITERUST_CONTROLS_FIXTURE_EXE
        ?execFileSync(process.env.LITERUST_CONTROLS_FIXTURE_EXE,[language],{encoding:'utf8'}):fixture('security_controls',language);
      for(const [name,run] of Object.entries({
        tunnelIndicator,tunnelProbe,hotSwitch,savedScope,
        peerImport:page=>secretDraftInvalidation(page,{vpn_importing:true}),
        peerEnable:page=>secretDraftInvalidation(page,{vpn_enabled:true,vpn_running:true,vpn_system_scope:true}),
        privateContext:page=>secretDraftInvalidation(page,{private_mode:true}),
        availableDraft
      })){
        const page=await browser.newPage({viewport:{width:980,height:740},offline:true,reducedMotion:'reduce'});
        const errors=[];page.on('pageerror',err=>errors.push(err.message));
        try{
          await page.setContent(html);
          await page.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};});
          await run(page);
          assert.deepEqual(errors,[]);
          console.log('PASS '+language+' '+name);
        }catch(e){failed++;console.error('FAIL '+language+' '+name+': '+e.message);}
        finally{await page.close();}
      }
    }
  }finally{await browser.close();}
  if(failed)process.exitCode=1;
}
main().catch(e=>{console.error(e);process.exitCode=1;});
