const assert = require('node:assert/strict');
const fs = require('node:fs');
const { chromium } = require('playwright');

(async () => {
  const browser = await chromium.launch({
    headless: true, executablePath: process.env.LITERUST_TEST_BROWSER_EXECUTABLE || undefined,
  });
  try {
    const page = await browser.newPage();
    await page.addInitScript({ content: fs.readFileSync('ui/page-activity.js', 'utf8') });
    const open = html => page.goto('data:text/html,' + encodeURIComponent(html));
    const state = () => page.evaluate(() => window.__liteRustCloseActivity?.());
    await open('<h1>Local fixture</h1>');
    assert.equal(await state(), 'unknown', 'no edit signal is not proof of a clean document');
    await open('<input type="password"><textarea></textarea><select><option>x</option></select><iframe srcdoc="<input>"></iframe>');
    // Poison accessors before the probe. Never depend on comparing secret values,
    // collecting labels, or inspecting a frame. Trusted keyboard input uses the engine,
    // not our JavaScript getters.
    await page.evaluate(() => {
      window.reads = [];
      for (const [proto, names] of [
        [HTMLInputElement.prototype, ['value', 'defaultValue', 'checked', 'defaultChecked', 'files']],
        [HTMLTextAreaElement.prototype, ['value', 'defaultValue']],
        [HTMLSelectElement.prototype, ['value', 'selectedIndex', 'options']],
        [HTMLOptionElement.prototype, ['selected', 'defaultSelected']],
        [HTMLIFrameElement.prototype, ['contentDocument', 'contentWindow']],
      ]) {
        for (const key of names) {
          const original = Object.getOwnPropertyDescriptor(proto, key);
          Object.defineProperty(proto, key, { ...original, get() { window.reads.push(key); throw Error('Unexpected read'); } });
        }
      }
      document.querySelector('input').dispatchEvent(new Event('input', { bubbles: true }));
    });
    assert.equal(await state(), 'unknown', 'untrusted event and opaque frame do not prove cleanliness');
    // Playwright locator DOM helpers can inspect fields themselves; focus using plain DOM, then real keys.
    await page.evaluate(() => document.querySelector('input').focus());
    await page.keyboard.type('abc');
    assert.equal(await state(), 'edited');
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Backspace');
    assert.equal(await state(), 'edited', 'deleting an edit is not evidence it was saved');
    assert.deepEqual(await page.evaluate(() => window.reads), []);
    await open('<iframe srcdoc="<input>"></iframe>');
    const frame = page.frames().find(f => f !== page.mainFrame());
    await frame.evaluate(() => document.querySelector('input').focus());
    await page.keyboard.type('abc');
    assert.equal(await state(), 'unknown', 'child-frame edits cannot make top-level state clean');
    assert.equal(await page.evaluate(() => Object.getOwnPropertyDescriptor(window, '__liteRustCloseActivity').writable), false);
    console.log('PASS: no site-value reads, default unknown, only trusted input yields an edited marker, reset on document replacement, child-frame unknown.');
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
