const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');

async function run() {
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 820 } });
    const html = fs.readFileSync('ui/toolbar.html', 'utf8')
      .replace('/* APPEARANCE_SCRIPT */', fs.readFileSync('ui/appearance.js', 'utf8'));
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.setContent(html);
    await page.evaluate(() => {
      window.sent = [];
      window.ipc = { postMessage: message => sent.push(JSON.parse(message)) };
      window.browserUpdate({
        tabs: [{ id: 1, title: 'One' }, { id: 2, title: 'Two' }, { id: 3, title: 'Three' }],
        active: 1, live_ids: [1, 2, 3], url: '', window_count: 2
      });
    });

    await page.locator('[data-tab-id="1"]').dragTo(page.locator('[data-tab-id="3"]'), {
      targetPosition: { x: 8, y: 12 }
    });
    assert.deepEqual(await page.evaluate(() => sent.at(-1)), {
      action: 'move_tab', source: 1, target: 3, after: false
    });
    await page.evaluate(() => {
      window.kept = document.querySelector('[data-tab-id="2"]');
      window.browserUpdate({ ...state, tabs: [state.tabs[1], state.tabs[0], state.tabs[2]], active: 0 });
    });
    assert.equal(await page.locator('.tab.active').getAttribute('data-tab-id'), '2');
    assert(await page.evaluate(() => kept === document.querySelector('[data-tab-id="2"]')));
    // Tab 3's connected shell moves from last to first. Both the browser's
    // state-preserving move and the older WebView fallback keep the same control.
    const restoreOrder=()=>page.evaluate(()=>window.browserUpdate({...state,
      tabs:[state.tabs[1],state.tabs[2],state.tabs[0]],active:0}));
    const moveLastFirst=()=>page.evaluate(()=>window.browserUpdate({...state,
      tabs:[state.tabs[2],state.tabs[0],state.tabs[1]],active:1}));
    for (const legacy of [false,true]) {
      if(legacy)await page.evaluate(()=>{document.getElementById('tab-body-3').parentElement.parentElement.moveBefore=undefined;});
      for (const part of ['body','close']) {
        await page.locator('#tab-'+part+'-3').focus();
        await moveLastFirst();
        assert.equal(await page.evaluate(()=>document.activeElement.id),'tab-'+part+'-3',
          'reordering must keep focus on the same surviving tab control');
        await page.keyboard.press('Enter');
        assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{
          action:part==='body'?'select_tab':'close_tab',index:0,tab_id:3
        });
        await restoreOrder();
      }
      await page.locator('#address').focus();
      await moveLastFirst();
      assert.equal(await page.evaluate(()=>document.activeElement.id),'address','outside focus must not be stolen');
      await restoreOrder();
    }
    // Removing a focused tab must not give a same-position replacement
    // its keyboard focus, especially on the destructive Close control.
    await page.locator('#tab-close-3').focus();
    await page.evaluate(()=>window.browserUpdate({...state,tabs:state.tabs.map(tab=>tab.id===3?{...tab,id:4}:tab)}));
    assert.equal(await page.locator('#tab-close-4').evaluate(el=>el===document.activeElement),false);
    console.log('PASS: tab reordering preserves keyboard focus on the same tab body or close control');
    await page.locator('#settings-button').click();
    await page.locator('[data-settings-category="browser"]').click();
    await page.evaluate(()=>{sent=[];});
    await page.locator('#new-window').click();
    assert.equal(await page.evaluate(() => sent.at(-1).action), 'new_window');
    await page.locator('#settings-button').click();
    await page.locator('[data-settings-category="browser"]').click();
    await page.evaluate(()=>{sent=[];});
    await page.locator('#next-window').click();
    assert.equal(await page.evaluate(() => sent.at(-1).action), 'next_window');
    // A service tab opens when Rust acknowledges the toolbar command.
    const ordinary = await page.evaluate(() => ({...state, settings_tab:false, service_panel:null}));
    await page.evaluate(value => { window.openPanel(null); window.browserUpdate(value); }, ordinary);
    await page.locator('#settings-button').click();
    assert.equal(await page.evaluate(() => sent.at(-1).action), 'show_settings');
    assert(await page.locator('#settings').isHidden());
    const appearance = {...ordinary, service_panel:'appearance'};
    await page.evaluate(value => window.browserUpdate(value), appearance);
    assert(await page.locator('#appearance').isVisible());
    await page.locator('#close-appearance').click();
    assert.deepEqual(await page.evaluate(() => sent.at(-1)), {
      action:'close_tab', index:ordinary.active, tab_id:ordinary.tabs[ordinary.active].id
    });
    await page.evaluate(value => window.browserUpdate(value), ordinary);
    assert(await page.locator('#appearance').isHidden());
    await page.evaluate(value => window.browserUpdate({
      ...value, live_ids:[], tabs:value.tabs.map(tab=>tab.id===1?{...tab,title:'Passwords',icon:'key'}:tab)
    }), ordinary);
    const key = page.locator('[data-tab-id="1"] [data-icon="key"]');
    assert.equal(await key.count(), 1);
    assert.equal(await key.evaluate(el=>getComputedStyle(el).opacity), '1');
    assert.deepEqual(errors, []);
    console.log('PASS: tab drag, active tab identity and ordinary window commands');
  } finally {
    await browser.close();
  }
}

run().catch(error => { console.error(error); process.exitCode = 1; });
