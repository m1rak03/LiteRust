const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');

(async () => {
  const browser = await chromium.launch({ headless: true, executablePath: process.env.LITERUST_TEST_BROWSER_EXECUTABLE || undefined });
  try {
    const settings = await browser.newPage({ viewport: { width: 670, height: 750 } });
    await settings.setContent(fs.readFileSync('ui/toolbar.html', 'utf8')
      .replace('/* APPEARANCE_SCRIPT */', fs.readFileSync('ui/appearance.js', 'utf8')));
    await settings.evaluate(() => {
      window.sent = [];
      window.ipc = { postMessage: json => sent.push(JSON.parse(json)) };
      window.browserUpdate({ tabs: [{ id: 1, title: 'Fixture' }], active: 0, live_ids: [1] });
      window.openPanel('settings');
    });
    await settings.locator('[data-settings-category=performance]').click();
    const selector = settings.locator('#resource-mode');
    assert.equal(await selector.inputValue(), 'manual');
    for (const mode of ['saver', 'performance', 'automatic', 'manual']) {
      await selector.selectOption(mode);
      assert.deepEqual(await settings.evaluate(() => sent.at(-1)), { action: 'set_resource_mode', mode });
    }
    await settings.locator('#background-policy').selectOption('idle_sites');
    assert.deepEqual(await settings.evaluate(() => sent.at(-1)), { action: 'set_background_policy', policy: 'idle_sites' });
    await settings.evaluate(() => window.browserUpdate({
      tabs: [{ id: 1, title: 'Fixture' }], active: 0, resource_mode: 'performance',
      background_policy: 'idle_sites', live_ids: [1],
    }));
    assert.equal(await settings.locator('#background-policy').isDisabled(), true);
    await settings.locator('#resource-refresh').click();
    assert.deepEqual(await settings.evaluate(() => sent.at(-1)), { action: 'sample_resources' });
    await settings.evaluate(() => window.resourcesUpdate([
      { total: 4, visible: 2, background: 2, pinned: 1, idle: 1, playing_audio: 1, downloading: 0 },
      { process_count: 6, private_bytes: 104857600, memory_coverage: 5, cpu_percent: 3, cpu_coverage: 6 },
    ]));
    assert.equal(await settings.locator('[data-metric=visible]').textContent(), '2');
    assert.equal(await settings.locator('[data-metric=private_bytes]').textContent(), '100 MiB (5/6)');
    assert.equal(await settings.locator('[data-metric=cpu_percent]').textContent(), '3%');
    assert.equal(await settings.locator('#resource-refresh').isEnabled(), true);

    const activity = fs.readFileSync('ui/page-activity.js', 'utf8');
    const sliders = await browser.newPage();
    await sliders.setContent(`<input type="range" aria-label="Volume">
      <input type="range" min="10" max="20" step="2" aria-label="Size">
      <input type="range" min="10" max="20" value="40" aria-label="Limit">`);
    await sliders.addScriptTag({ content: activity });
    const sliderRelease = () => sliders.evaluate(() => window.__liteRustReleasePosition());
    assert.deepEqual(await sliders.locator('input').evaluateAll(fields => fields.map(f => f.value)), ['50','16','20']);
    assert.deepEqual(await sliderRelease(), [0,0], 'untouched sliders have browser-normalized range defaults');
    const size = sliders.getByRole('slider', { name: 'Size' });
    await size.evaluate(f => { f.value = '18'; }); // a scripted page update, without input events
    assert.equal(await sliderRelease(), null, 'a nondefault slider value still protects the tab');
    await size.evaluate(f => { f.value = '16'; });
    assert.deepEqual(await sliderRelease(), [0,0]);
    await size.press('ArrowRight');
    await size.press('ArrowLeft');
    assert.equal(await size.inputValue(), '16');
    assert.equal(await sliderRelease(), null, 'trusted edits still protect a slider even after undo');
    await sliders.close();
    const colors = await browser.newPage();
    await colors.setContent('<input type="color" aria-label="Implicit"><input type="color" value="#AABBCC" aria-label="Explicit">');
    await colors.addScriptTag({content: activity});
    const colorRelease = () => colors.evaluate(() => window.__liteRustReleasePosition());
    const explicit = colors.getByLabel('Explicit');
    assert.deepEqual(await colors.locator('input').evaluateAll(fields => fields.map(f => f.value)), ['#000000', '#aabbcc']);
    assert.deepEqual(await colorRelease(), [0,0], 'untouched color pickers have normalized defaults');
    await explicit.evaluate(f => { f.value = '#123456'; });
    assert.equal(await colorRelease(), null, 'nondefault color must still protect the tab');
    await explicit.evaluate(f => { f.value = f.defaultValue; });
    assert.deepEqual(await colorRelease(), [0,0], 'returning scripted color to default permits release');
    console.log('PASS: pristine color pickers permit release; nondefault color protects the tab');
    await colors.close();
    const page = await browser.newPage();
    await page.setContent('<input aria-label="Draft"><main style="height:5000px">Example</main>');
    await page.addScriptTag({content: activity});
    const release = () => page.evaluate(() => window.__liteRustReleasePosition());
    await page.evaluate(() => window.scrollTo(0,200));
    assert.deepEqual(await release(), [0,200]);
    await page.evaluate(() => {
      const video = document.createElement('video');
      const canvas = document.createElement('canvas');
      canvas.width = canvas.height = 16;
      const context = canvas.getContext('2d');
      context.fillRect(0,0,16,16);
      video.muted = true;
      video.srcObject = canvas.captureStream(10);
      document.body.append(video);
      const drawing = setInterval(() => context.fillRect(0,0,16,16), 30);
      const deadline = new Promise((_, reject) => setTimeout(() => reject(new Error('Video did not play')), 1500));
      return Promise.race([video.play(), deadline]).finally(() => clearInterval(drawing));
    });
    assert.equal(await release(), null);
    await page.evaluate(() => document.querySelector('video').remove());
    assert.deepEqual(await release(), [0,200]);
    await page.getByRole('textbox', { name: 'Draft' }).fill('Unsaved');
    assert.equal(await release(), null);
    await page.getByRole('textbox', { name: 'Draft' }).fill('');
    assert.equal(await release(), null);
    console.log('PASS: memory modes, partial metrics, pristine/edited sliders, live muted video and unsaved form protection');
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
