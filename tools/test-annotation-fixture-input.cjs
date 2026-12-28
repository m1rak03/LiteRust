'use strict';
// The synthetic test page's trusted pointer gate, in Chromium, not native HWND evidence.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { chromium } = require('playwright');
async function run() {
  const b = await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM ? {executablePath:process.env.LITERUST_CHROMIUM} : {})});
  try {
    const page = await b.newPage({viewport:{width:620,height:360}});
    await page.exposeFunction('collectForTest', message => seen.push(message));
    const seen=[];
    await page.addInitScript(() => { window.ipc = {postMessage: x => window.collectForTest(x)}; });
    await page.route('https://fixture.invalid/',r=>r.fulfill({contentType:'text/html',body:fs.readFileSync('examples/annotation_layer/fixture.html')}));
    await page.goto('https://fixture.invalid/');
    await page.locator('button').focus();
    await page.keyboard.press('Enter');
    await page.locator('button').evaluate(b => b.click());
    await page.evaluate(()=>window.collectForTest('barrier'));
    assert.ok(!seen.includes('start'), 'Keyboard activation is trusted but must NOT arm a physical click-through gate');
    await page.mouse.click(120,120);
    await page.waitForFunction(()=>document.activeElement.id==='base');
    await page.mouse.click(120,120);
    await page.keyboard.press('5');
    await page.evaluate(()=>window.collectForTest('barrier'));
    assert.equal(seen.filter(x=>x==='start').length,1);
    const pos = JSON.parse(seen.find(x=>x.startsWith('{')));
    assert.deepEqual(pos,{x:120,y:120});
    assert.equal(seen.filter(x=>x==='digit:5').length,1);
    console.log('PASS trusted keyboard activation and script clicks cannot arm; real Chromium mouse and focused keyboard reach the fixture');
  } finally {await b.close();}
}
run().catch(e=>{console.error(e);process.exitCode=1});
