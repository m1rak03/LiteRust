const {chromium}=require('playwright'),assert=require('node:assert/strict');
const fixture=require('./rust-fixture.cjs');
(async()=>{const browser=await chromium.launch({headless:true,executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH||undefined});try{
const page=await browser.newPage({viewport:{width:1280,height:800}});const errors=[];page.on('pageerror',e=>errors.push(e.message));
await page.setContent(fixture('security_controls'));await page.evaluate(()=>{window.sent=[];window.ipc={postMessage:m=>sent.push(JSON.parse(m))};window.browserUpdate({...state,settings_tab:false});window.openPanel('settings');});
assert.equal(await page.evaluate(()=>sent.at(-1).action),'show_settings');
await page.evaluate(()=>window.browserUpdate({...state,settings_tab:true}));
assert(await page.locator('#settings').isVisible());
await page.evaluate(()=>window.browserUpdate({...state,settings_tab:false}));
assert(await page.locator('#settings').isHidden());
await page.evaluate(()=>window.browserUpdate({...state,settings_tab:true}));
await page.locator('[data-settings-category=all]').click();
// Keyboard zoom is in ten-point steps and stored profiles may contain any
// integer in 50..200. Saving an unrelated field must not silently change it.
for (const locale of ['ru', 'en']) {
  const ui=await browser.newPage();
  try {
    await ui.setContent(fixture('security_controls', locale));
    await ui.evaluate(() => window.browserUpdate({...state, settings_tab:true, private_mode:true}));
    assert.equal(await ui.locator('[data-menu=google-passwords-menu] small').innerText(),locale==='en'?'Official site in a LiteRust tab':'Официальный сайт во вкладке LiteRust');
    assert.equal(await ui.locator('[data-menu=import-bookmarks] small').innerText(),locale==='en'?'Bookmark import is unavailable in private windows.':'Импорт закладок недоступен в приватном окне.');
    assert.equal(await ui.locator('[data-menu=export-bookmarks] small').innerText(),locale==='en'?'Bookmark export is unavailable in private windows.':'Экспорт закладок недоступен в приватном окне.');
    // Private windows do not use a persistent profile. Test real localized
    // controls and their outgoing IPC, including Reset's unmasked payload.
    await ui.locator('[data-settings-category=browser]').click();
    const history=ui.locator('#browser-history_enabled'),startup=ui.locator('#browser-startup');
    const language=ui.locator('#browser-language'),external=ui.locator('#google-external');
    assert.equal(await history.isChecked(),false,locale+' private history must be shown as off');
    for(const field of [history,startup,language,external]) assert(await field.isDisabled());
    const privateHistory=locale==='en'?'Browsing history is not recorded in private windows.':'В приватном окне история посещений не записывается.';
    for(const id of ['browser-history-hint','history-recording-guide']) assert.equal(await ui.locator('#'+id).textContent(),privateHistory);
    assert.equal(await ui.locator('#google-external-hint').textContent(),locale==='en'?'The external browser is unavailable from a private window.':'Внешний браузер недоступен из приватного окна.');
    assert.equal(await startup.inputValue(),'new_tab');
    assert.equal(await language.inputValue(),locale);
    await ui.evaluate(()=>{window.sent=[];window.ipc={postMessage:m=>sent.push(JSON.parse(m))};});
    await ui.locator('#browser-zoom_percent').selectOption('125');
    await ui.locator('#save-browser-settings').click();
    const applied=await ui.evaluate(()=>sent.filter(x=>x.action==='set_browser_settings').at(-1));
    assert.deepEqual(applied.fields,['zoom_percent']);
    assert.equal(applied.value.zoom_percent,125);
    assert.equal(await ui.locator('#browser-settings-status').innerText(),locale==='en'?'Changes submitted for this private window only.':'Изменения отправлены только для этого приватного окна.');
    await ui.locator('#reset-browser-settings').click();
    const reset=await ui.evaluate(()=>sent.filter(x=>x.action==='set_browser_settings').at(-1));
    assert.equal(reset.fields,undefined);
    assert.equal(reset.value.history_enabled,false);
    assert.equal(reset.value.startup,'new_tab');
    assert.equal(reset.value.language,locale);
    assert.equal(reset.value.zoom_percent,100);
    await ui.evaluate(() => window.browserUpdate({...state, private_mode:false, browser_settings:{...browserDefaults}}));
    for(const field of [history,startup,language,external]) assert(await field.isEnabled());
    assert.notEqual(await ui.locator('#browser-history-hint').textContent(),privateHistory);
    assert(await history.isChecked());
    assert.equal(await startup.inputValue(),'restore');
    for (const zoom of [120, 133, 125]) {
      await ui.evaluate(zoom=>{
        window.sent=[];window.ipc={postMessage:m=>sent.push(JSON.parse(m))};
        window.browserUpdate({...state,settings_tab:true,browser_settings:{...state.browser_settings,zoom_percent:zoom}});
      },zoom);
      await ui.locator('[data-settings-category=browser]').click();
      const zoomField=ui.locator('#browser-zoom_percent');
      assert.equal(await zoomField.inputValue(),String(zoom),locale+' must display saved zoom '+zoom);
      await ui.locator('#browser-home_url').fill('https://home.example/'+zoom);
      await ui.locator('#save-browser-settings').click();
      const savedZoom=await ui.evaluate(()=>sent.filter(x=>x.action==='set_browser_settings').at(-1)?.value.zoom_percent);
      assert.equal(savedZoom,zoom,locale+' must not change zoom when saving a different field');
    }
    assert.equal(await ui.locator('#browser-zoom_percent option').count(),9,'do not accumulate temporary choices');
  } finally { await ui.close(); }
}
console.log('PASS: RU/EN private settings reflect no history or restore, preserve UI language on reset and permit session-only zoom');
console.log('PASS: RU/EN preserve 120%, 133% and preset 125% zoom through unrelated saves; temporary options do not accumulate');
await page.locator('#pref-custom_accent').check();await page.locator('#pref-accent').fill('#22aaff');await page.locator('#pref-accent').dispatchEvent('change');
assert.equal(await page.evaluate(()=>sent.at(-1).value.accent),0x22aaff);assert.equal((await page.evaluate(()=>getComputedStyle(document.documentElement).getPropertyValue('--accent'))).trim(),'#22aaff');
await page.locator('#pref-font_size').selectOption('16');assert.equal(await page.evaluate(()=>sent.at(-1).value.font_size),16);
await page.locator('#pref-corner_radius').focus();await page.locator('#pref-corner_radius').evaluate(el=>{el.value='17';el.dispatchEvent(new Event('input'));});await page.evaluate(()=>window.browserUpdate({...state}));assert.equal(await page.locator('#pref-corner_radius').inputValue(),'17');await page.locator('#pref-corner_radius').dispatchEvent('change');assert.equal(await page.evaluate(()=>sent.at(-1).value.corner_radius),17);
await page.locator('#browser-home_url').fill('https://home.example/');await page.evaluate(()=>window.browserUpdate({...state,url:'https://elsewhere.example'}));assert.equal(await page.locator('#browser-home_url').inputValue(),'https://home.example/');
await page.locator('#browser-startup').selectOption('home');await page.locator('#browser-zoom_percent').selectOption('125');await page.locator('#browser-history_enabled').uncheck();await page.locator('#save-browser-settings').click();
const saved=await page.evaluate(()=>sent.at(-1));assert.equal(saved.action,'set_browser_settings');assert.equal(saved.value.startup,'home');assert.equal(saved.value.zoom_percent,125);assert.equal(saved.value.history_enabled,false);
await page.locator('#browser-home_url').fill('https://user:password@example.org');const n=await page.evaluate(()=>sent.length);await page.locator('#save-browser-settings').click();assert.equal(await page.evaluate(()=>sent.length),n);
await page.locator('#settings-search').fill('размытие');assert.equal(await page.locator('.settings-cards>article:visible').count(),1);await page.locator('#settings-search').fill('');
await page.locator('#reset-browser-settings').click();assert.equal(await page.evaluate(()=>sent.at(-1).value.zoom_percent),100);
await page.locator('#reset-customization').click();assert.equal(await page.evaluate(()=>sent.at(-1).value.accent),null);
await page.setViewportSize({width:690,height:800});assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
for(const layout of ['0','1','2']){await page.setContent(fixture('newtab_settings',layout));assert.equal(await page.locator('.shortcut').count(),16);assert(!(await page.locator('.header-actions').isVisible()));if(layout==='2')assert(!(await page.locator('.workspace').isVisible()));for(const width of [1280,690]){await page.setViewportSize({width,height:800});assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));}}
await page.evaluate(()=>window.applyCustomization({accent:0}));assert.equal(await page.locator('.search-submit').evaluate(el=>getComputedStyle(el).color),'rgb(255, 255, 255)');
await page.evaluate(()=>window.applyCustomization({accent:0xffffff}));assert.equal(await page.locator('.search-submit').evaluate(el=>getComputedStyle(el).color),'rgb(17, 24, 39)');
await page.evaluate(()=>window.applyCustomization({accent:null}));assert.equal(await page.locator('.search-submit').evaluate(el=>getComputedStyle(el).color),'rgb(23, 19, 39)');
assert.deepEqual(errors,[]);console.log('PASS: appearance controls, safe home, draft preservation, search, reset, slider drafts, accent contrast, layouts and responsive pages');
}finally{await browser.close();}})().catch(e=>{console.error(e);process.exit(1)});
