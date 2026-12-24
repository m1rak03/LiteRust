const assert = require('node:assert/strict');
const { chromium } = require('playwright');
const fixture = require('./rust-fixture.cjs');

const base = {
  tabs: [{id:1,title:'One'}, {id:2,title:'Two'}], active:0, live_ids:[1,2], url:'',
  vpn_selected:0, vpn_nodes:['Test'.repeat(120),'Second'], vpn_details:['TCP'.repeat(90),'TLS'],
  vpn_enabled:true, vpn_running:true, customization:{font_size:16},
};
const split = {panes:[1,2], focus:'first', axis:'horizontal', percent:50, urls:['','']};

async function checkVpn(page) {
  const update = patch => page.evaluate(data => window.browserUpdate(data), {...base,...patch});
  for (const [width,height,theme,design,dual] of [[1120,780,10,0,false],[690,400,7,4,true]]) {
    await page.setViewportSize({width,height});
    await update({appearance:{theme,design},split:dual?split:null});
    await page.evaluate(() => window.openPanel('vpn'));
    const box = await page.locator('#vpn').boundingBox();
    const top = dual ? 172 : 108;
    assert.deepEqual(box, {x:width-570,y:top,width:560,height:Math.min(440,height-top)});
    assert(await page.locator('#vpn,.vpn-connection,.vpn-servers,#vpn-server-list').evaluateAll(
      items => items.every(el => el.scrollWidth <= el.clientWidth+1)));
    assert(await page.locator('.vpn-connection > :visible').evaluateAll(items => items.every(
      (el,i) => !i || items[i-1].getBoundingClientRect().bottom <= el.getBoundingClientRect().top)));
    assert.equal(await page.locator('#vpn-server').getAttribute('title'), base.vpn_nodes[0]);
  }
  await update({});
  page.once('dialog', dialog => dialog.dismiss());
  await page.locator('#vpn-scope').selectOption('system');
  assert.equal(await page.locator('#vpn-scope').inputValue(), 'browser');
  assert.equal(await page.evaluate(() => sent.some(m => m.action==='vpn_apply')), false);
  await page.locator('.server-row').last().click();
  await update({vpn_details:['TLS','WebSocket']});
  assert.equal(await page.locator('#vpn-selected-detail').textContent(), 'WebSocket');
  await page.locator('#vpn-search').fill(' websocket ');
  assert.equal(await page.locator('.server-row:visible').count(), 1);
  await update({vpn_enabled:false,vpn_running:false,split});
  await page.locator('#vpn-open-import').click();
  await page.locator('#vpn-key').fill('sample');
  await page.locator('#vpn-import').scrollIntoViewIfNeeded();
  assert(await page.locator('#vpn-import').evaluate(el => {
    const r=el.getBoundingClientRect();
    return document.elementFromPoint(r.x+r.width/2,r.y+r.height/2)===el;
  }));
  await page.keyboard.press('Escape');
  assert(await page.locator('#vpn-import-dialog').isHidden());
  assert(await page.locator('#vpn-open-import').evaluate(el => document.activeElement===el));
  assert.equal(await page.locator('#vpn-key').inputValue(), '');
  await page.locator('#vpn-open-import').click();
  await page.locator('#vpn-key').fill('sample');
  await page.locator('#vpn-toolbar').click();
  await page.locator('#vpn-toolbar').click();
  assert(await page.locator('#vpn-import-dialog').isHidden());
  assert.equal(await page.locator('#vpn-key').inputValue(), '');
  await page.keyboard.press('Escape');
  assert(await page.locator('#vpn').isHidden());
}

(async () => {
  const browser=await chromium.launch({headless:true});
  try {
    for (const language of ['ru','en']) {
      const page=await browser.newPage({offline:true,reducedMotion:'reduce'});
      const errors=[];
      page.on('pageerror', error => errors.push(error.message));
      await page.setContent(fixture('security_controls',language));
      await page.evaluate(() => {
        window.sent=[];
        window.ipc={postMessage:value => sent.push(JSON.parse(value))};
      });
      await checkVpn(page);
      assert.deepEqual(errors,[]);
      await page.close();
    }
    console.log('PASS: RU/EN VPN popup geometry, long labels, import, scope cancellation and server refresh.');
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode=1; });
