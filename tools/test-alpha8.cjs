const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fixture = require('./rust-fixture.cjs');

(async () => {
  const browser = await chromium.launch({ headless: true });
  try {
    const errors = [];
    const page = await browser.newPage({
      offline: true, reducedMotion: 'reduce', viewport: { width: 690, height: 780 },
    });
    page.on('pageerror', error => errors.push(error.message));
    page.setDefaultTimeout(5000);
    const el = selector => page.locator(selector);
    const last = action => page.evaluate(action => sent.filter(msg => msg.action === action).at(-1), action);
    const reply = (request, items, online = false) => page.evaluate(({request, items, online}) => {
      window.showSuggestions(request.query, items, request.request, online);
    }, {request, items, online});
    const rows = [
      {title: 'rust.example', detail: 'Google', label: 'Suggestion', completion: 'rust.example',
        action: {kind: 'search', query: 'rust.example'}},
      {title: 'Rust', detail: 'https://rust.example/', label: 'Bookmark', completion: 'https://rust.example/',
        action: {kind: 'visit', url: 'https://rust.example/'}},
    ];
    await page.setContent(fixture('security_controls'));
    await page.evaluate(() => {
      window.sent = [];
      window.ipc = {postMessage: msg => sent.push(JSON.parse(msg))};
      window.browserUpdate({
        tabs: [{id: 1, title: 'Rust'}], active: 0, live_ids: [1], current_workspace: 0,
        appearance: {design: 0, theme: 10}, customization: {font_size: 15},
        saved_palettes: {Night: {background_color: 0x112233, accent: 0xabcdef, palette: Array(32).fill(null)}},
      });
      window.openPanel('appearance');
    });
    const displayedColors = () => page.evaluate(() => ({
      background: getComputedStyle(document.body).backgroundColor,
      text: getComputedStyle(document.body).color,
      accent: getComputedStyle(document.documentElement).getPropertyValue('--accent'),
      picker: document.getElementById('palette-accent').value,
    }));
    const themeColors = await displayedColors();
    await el('#my-palettes summary').click();
    await el('#palette-use').click();
    assert.equal((await last('set_appearance')).base_palette.background_color, 0x112233);
    await el('#reset-user-colors').click();
    assert.deepEqual(await last('set_appearance'),
      {action:'set_appearance', design:0, theme:10, clear_base:true, reset_colors:true});
    assert.equal(await el('#palette-list option').count(), 1);
    assert.deepEqual(await displayedColors(), themeColors);
    await el('#palette-undo').click();
    assert.equal((await last('set_appearance')).base_palette.accent, 0xabcdef);
    await el('#palette-accent').fill('#f0a444');
    await el('#palette-editor summary').click();
    const slot = el('#palette-rows [maxlength="9"]').first();
    await slot.fill('#123456');
    await slot.press('Tab');
    assert.equal((await last('set_customization')).value.palette[0], 0x123456ff);
    // Force the browser's queued details/toggle ordering rather than depending
    // on how quickly Playwright delivers the subsequent input.
    const closePalette = () => page.evaluate(()=>new Promise(resolve=>{
      const editor=document.getElementById('palette-editor');
      editor.addEventListener('toggle',()=>resolve(),{once:true});
      editor.querySelector('summary').click();
    }));
    const queuedPaletteDraft = value => page.evaluate(value=>new Promise(resolve=>{
      const editor=document.getElementById('palette-editor');
      const fields=editor.querySelectorAll('input[maxlength="9"]'),input=fields[1];
      editor.addEventListener('toggle',()=>resolve({after:input.value,before,peer:fields[2].value}),{once:true});
      editor.querySelector('summary').click();
      input.focus();input.select();
      document.execCommand('insertText',false,value);
      const before=input.value;
    }),value);
    await closePalette();
    await page.evaluate(()=>{
      const palette=[...state.customization.palette];palette[2]=0xaabbccff;
      window.browserUpdate({...state,customization:{...state.customization,palette}});
    });
    assert.deepEqual(await queuedPaletteDraft('#654321'),{before:'#654321',after:'#654321',peer:'#aabbccff'},
      'queued toggle must keep the focused draft and refresh other fields from the host');
    const secondSlot=el('#palette-rows [maxlength="9"]').nth(1);
    await secondSlot.press('Tab');
    assert.equal((await last('set_customization')).value.palette[1], 0x654321ff);
    assert.equal((await last('set_customization')).value.palette[0], 0x123456ff);
    assert.equal((await last('set_customization')).value.palette[2], 0xaabbccff);
    await closePalette();
    const beforeInvalid=await page.evaluate(()=>sent.filter(msg=>msg.action==='set_customization').length);
    assert.deepEqual(await queuedPaletteDraft('#abcd'),{before:'#abcd',after:'#abcd',peer:'#aabbccff'});
    await secondSlot.press('Tab');
    assert.equal(await secondSlot.inputValue(),'#654321ff','invalid drafts restore the saved color on blur');
    assert.equal(await page.evaluate(()=>sent.filter(msg=>msg.action==='set_customization').length),beforeInvalid);
    await el('#palette-undo').click();
    assert.equal((await last('set_customization')).value.palette[1],null);
    assert.equal(await secondSlot.inputValue(),'');
    assert.equal((await last('set_customization')).value.palette[2],0xaabbccff);
    assert.equal(await el('#palette-rows [maxlength="9"]').nth(2).inputValue(),'#aabbccff');
    await el('#appearance details').filter({has:el('#theme-filter')}).locator('summary').click();
    const theme = el('.theme-choice[data-theme="10"]');
    await theme.click();
    await el('#theme-color-choice [value=cancel]').click();
    assert.equal(await page.evaluate(() => state.customization.accent), 0xf0a444);
    await theme.click();
    await el('#theme-color-choice [value=reset]').click();
    await page.waitForFunction(() => !state.base_palette && state.customization.accent === null);
    assert.equal(await slot.inputValue(), '');
    assert.equal(await secondSlot.inputValue(), '');
    assert.equal(await el('#palette-rows [maxlength="9"]').nth(2).inputValue(),'');
    assert(await page.evaluate(()=>state.customization.palette.every(value=>value===null)));
    assert.equal(await page.evaluate(() => state.customization.font_size), 15);
    assert.equal((await last('set_appearance')).reset_colors, true);
    assert.deepEqual(await displayedColors(), themeColors);
    const fileChooser = page.waitForEvent('filechooser');
    await el('#palette-open-file').click();
    const palette = {background_color: 0x212121, accent: 0x34abcd, palette: Array(32).fill(null)};
    await (await fileChooser).setFiles({name:'colors.json', mimeType:'application/json',
      buffer:Buffer.from(JSON.stringify(palette))});
    await page.waitForFunction(() => state.base_palette?.accent === 0x34abcd);
    assert.equal(await el('#palette-accent').inputValue(), '#34abcd');
    await el('#reset-user-colors').click();
    assert.deepEqual(await displayedColors(), themeColors);

    await page.evaluate(() => { window.openPanel('settings'); window.selectSettingsCategory('search'); });
    const toggle = el('#online-suggestions');
    assert.equal(await toggle.isChecked(), false);
    await toggle.check();
    assert.deepEqual(await last('set_online_suggestions'), {action:'set_online_suggestions', enabled:true});
    await page.evaluate(() => window.browserUpdate({...state, private_mode:true, online_suggestions:true}));
    assert.equal(await toggle.isChecked(), false);
    assert.equal(await toggle.isDisabled(), true);
    await page.evaluate(() => { window.browserUpdate({...state, private_mode:false}); window.openPanel(null); });
    const top = el('#address');
    await top.fill('');
    await top.click();
    await page.waitForFunction(() => sent.some(msg => msg.action === 'suggest' && !msg.query));
    await top.fill('rust');
    await page.waitForFunction(() => sent.some(msg => msg.action === 'suggest' && msg.query === 'rust'));
    const request = await last('suggest');
    await reply(request, rows);
    await top.press('ArrowDown');
    await reply(request, rows.slice(1), true);
    await top.press('Enter');
    assert.deepEqual((await last('omnibox_pick')).target, rows[0].action);

    await page.evaluate(() => window.openPanel('tools'));
    for (const key of ['AC','0','.','1','+','0','.','2','=']) {
      await el('.calc-keys [data-key="' + key + '"]').click();
    }
    assert.equal(await el('#calc-a').inputValue(), '0.3');
    for (const key of ['×','3','±','=']) await el('.calc-keys [data-key="' + key + '"]').click();
    assert.equal(await el('#calc-result').textContent(), '-0.9');
    await el('#tool-print').click();
    const sheet = el('#pdf-sheet');
    assert(await sheet.evaluate(node => node.clientHeight > node.clientWidth));
    await el('#pdf-orientation').selectOption('landscape');
    assert(await sheet.evaluate(node => node.clientWidth > node.clientHeight));
    assert(await el('#print').evaluate(node => node.scrollWidth <= node.clientWidth));

    await page.goto('about:blank');
    await page.setContent(fixture('newtab-preview'));
    await page.evaluate(() => { window.sent = []; window.homeSend = msg => sent.push(msg); });
    const home = el('#q');
    const options = el('#home-suggestions [role=option]');
    const ask = async text => {
      await home.fill(text);
      await page.waitForFunction(text => sent.some(msg => msg.action === 'home_suggest' && msg.query === text), text);
      return last('home_suggest');
    };
    const stale = await ask('rus');
    const current = await ask('rust');
    await reply(stale, rows);
    assert.equal(await options.count(), 0);
    await reply(current, rows);
    await home.press('ArrowDown');
    await reply(current, rows.slice(1), true);
    await home.press('Tab');
    assert.equal(await home.inputValue(), 'rust.example');
    await home.press('Enter');
    assert.deepEqual(await last('home_search'), {action:'home_search',query:'rust.example'});
    const next = await ask('site');
    await reply(next, rows);
    await home.press('Escape');
    await reply(next, rows, true);
    assert.equal(await options.count(), 0);
    await reply(await ask('sites'), rows);
    await options.last().click();
    assert.deepEqual(await last('navigate'), {action:'navigate',value:'https://rust.example/'});
    await page.goto('about:blank');
    await page.setContent(fixture('security_controls', 'en'));
    await page.evaluate(() => {
      window.browserUpdate({tabs:[{id:1,title:'Test'}], active:0, live_ids:[1],
        appearance:{design:0, theme:7}, saved_palettes:{}});
      window.openPanel('appearance');
    });
    await el('#my-palettes summary').click();
    await el('#palette-editor summary').click();
    assert.equal(await el('#reset-user-colors').textContent(), 'Restore theme colors');
    assert(await el('#palette-use').isDisabled());
    assert.equal(await el('#palette-rows label').count(), 32);
    for (const id of ['palette-editor','my-palettes','tools','print']) {
      assert.doesNotMatch(await el('#'+id).textContent(), /[а-яё]/iu);
    }
    assert(await el('#appearance').evaluate(node => node.scrollWidth <= node.clientWidth));
    assert.deepEqual(errors, []);
    console.log('PASS: palette reset and undo, private toggle, both suggestion lists, calculator and paper layout');
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
