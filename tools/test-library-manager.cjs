const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');

async function run() {
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ viewport: { width: 690, height: 600 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('dialog', dialog => dialog.accept());
    const html = fs.readFileSync('ui/toolbar.html', 'utf8')
      .replace('/* APPEARANCE_SCRIPT */', fs.readFileSync('ui/appearance.js', 'utf8'));
    // The native bookmark commands are unavailable in private windows. Both
    // settings categories must say so before offering a pointless file picker.
    const findings = [];
    for (const privateMode of [true, false]) {
      const settings = await browser.newPage({ viewport: { width: 960, height: 760 }, offline: true });
      try {
        settings.on('pageerror', error => errors.push(error.message));
        await settings.setContent(html);
        await settings.evaluate(privateMode => {
          window.sent = [];
          window.ipc = { postMessage: message => sent.push(JSON.parse(message)) };
          window.browserUpdate({ ...state, private_mode: privateMode });
          window.openPanel('settings');
        }, privateMode);
        for (const [category, selector] of [['accounts', '[data-menu="%s"]'], ['browser', '#%s']]) {
          await settings.locator('[data-settings-category=' + category + ']').click();
          const importer = settings.locator(selector.replace('%s', 'import-bookmarks'));
          const exporter = settings.locator(selector.replace('%s', 'export-bookmarks'));
          assert(await importer.isVisible() && await exporter.isVisible());
          if (await importer.isDisabled() !== privateMode || await exporter.isDisabled() !== privateMode)
            findings.push(category + ': wrong bookmark transfer state, private=' + privateMode);
          if (category === 'accounts' && privateMode) {
            for (const control of [importer, exporter]) {
              if (!(await control.locator('small').innerText()).includes('недоступен в приватном окне'))
                findings.push('private action lacks a visible reason');
            }
          }
          if (!await importer.isDisabled()) {
            const [chooser] = await Promise.all([settings.waitForEvent('filechooser'), importer.click()]);
            await chooser.setFiles([]); // Cancel without reading any file.
            if (privateMode) findings.push(category + ': private import opened the file chooser');
          }
          if (!await exporter.isDisabled()) await exporter.click();
        }
        assert.equal(await settings.evaluate(() => sent.filter(m => m.action === 'export_bookmarks').length), privateMode ? 0 : 2);
        assert.equal(await settings.evaluate(() => sent.some(m => m.action === 'import_bookmarks')), false);
        await settings.locator('[data-settings-category=accounts]').click();
        const manager = settings.locator('[data-menu=google-passwords-menu]');
        if (!(await manager.locator('small').textContent()).includes('LiteRust'))
          findings.push('Google Password Manager description does not name its LiteRust tab');
        await manager.click(); // Inspect the UI command; no website is opened by this fixture.
        assert.equal(await settings.evaluate(() => sent.at(-1).action), 'open_google_passwords');
      } finally { await settings.close(); }
    }
    assert.deepEqual(findings, []);
    console.log('PASS: regular/private bookmark transfer controls and chooser cancellation; password manager destination');
    await page.setContent(html);
    await page.evaluate(() => {
      window.sent = [];
      window.ipc = { postMessage: message => sent.push(JSON.parse(message)) };
      window.openPanel('downloads-manager');
      window.entries = [
        { id: 1, name: 'one.zip', source: 'https://example.com/one', has_folder: true,
          status: 'running', progress: { received: 50, total: 100, can_pause: true, can_cancel: true } },
        { id: 2, name: '<b>two.txt</b>', has_folder: true, status: 'completed',
          source: 'https://example.com/two', progress: { received: 100, total: 100 } },
      ];
      window.downloadManagerUpdate(entries);
    });
    // A tooltip alone does not reveal the real suffix on a narrow window.
    const endingVisible = await page.evaluate(() => {
      const saved = entries[0].name;
      entries[0].name = 'x'.repeat(231) + '.txt';
      window.downloadManagerUpdate(entries);
      const title = document.querySelector('[data-download-id="1"] .library-record-title');
      const range = document.createRange();
      range.selectNodeContents(title);
      range.setStart(title.firstChild, title.textContent.length - 4);
      const end = range.getBoundingClientRect(), box = title.getBoundingClientRect();
      const fits = end.left >= box.left - 1 && end.right <= box.right + 1 &&
        end.top >= box.top - 1 && end.bottom <= box.bottom + 1;
      entries[0].name = saved;
      window.downloadManagerUpdate(entries);
      return fits;
    });
    assert(endingVisible, 'filename suffix must be visible without a hover');
    // Exercise the actual standalone library template as well as the toolbar.
    const library = await browser.newPage({ viewport: { width: 320, height: 600 } });
    library.on('pageerror', error => errors.push(error.message));
    await library.setContent(fs.readFileSync('ui/library.html', 'utf8')
      .replace('__TITLE__', 'Загрузки')
      .replace('__LEAD__', 'Локальная проверка')
      .replace('<!-- ENTRIES -->', '<div class="entry"><span class="entry-text"><strong class="download-name">' +
        'x'.repeat(231) + '.txt</strong><small>https://fixture.example/file</small></span><span class="tag">Готово</span></div>'));
    for (const width of [320, 690, 1120]) {
      await library.setViewportSize({ width, height: 600 });
      assert(await library.evaluate(() => {
        const title = document.querySelector('.download-name'), range = document.createRange();
        range.selectNodeContents(title);
        range.setStart(title.firstChild, title.textContent.length - 4);
        const end = range.getBoundingClientRect(), box = title.getBoundingClientRect();
        return end.left >= box.left - 1 && end.right <= box.right + 1 &&
          end.top >= box.top - 1 && end.bottom <= box.bottom + 1 &&
          document.documentElement.scrollWidth <= innerWidth;
      }), 'standalone library suffix must remain visible at ' + width);
    }
    await library.close();
    const entry = page.locator('[data-download-id="1"]');
    await page.waitForTimeout(500);
    assert.equal(await page.evaluate(() => sent.some(message => message.action === 'download_refresh')), false);
    await page.evaluate(() => {
      entries[0].progress.received = 80;
      window.downloadManagerUpdate(entries);
    });
    assert.equal(await entry.locator('progress').getAttribute('value'), '80');
    await entry.getByRole('button', { name: 'Пауза' }).click();
    assert.deepEqual(await page.evaluate(() => sent.find(m => m.action === 'download_control')),
      { action: 'download_control', id: 1, operation: 'pause' });
    await page.evaluate(() => {
      entries[0].status = 'paused';entries[0].progress.can_pause = false;
      entries[0].progress.can_resume = true;window.downloadManagerUpdate(entries);
    });
    await entry.getByRole('button', { name: 'Возобновить' }).click();
    await entry.getByRole('button', { name: 'Отменить загрузку' }).click();
    await page.locator('#download-filter').selectOption('completed');
    assert.equal(await page.locator('#download-list .library-record:visible').count(), 1);
    assert.equal(await page.locator('[data-download-id="2"] strong').textContent(), '<b>two.txt</b>');
    await page.getByRole('button', { name: 'Открыть папку' }).click();
    assert.deepEqual(await page.evaluate(() => sent.at(-1)), { action: 'download_folder', id: 2 });
    await page.locator('#download-search').fill('nothing');
    assert(await page.locator('#download-empty').isVisible());

    await page.evaluate(() => {
      window.openPanel('bookmarks-manager');
      window.bookmarkManagerUpdate({
        folders: ['Work'],
        items: [
          { url: 'https://example.com/alpha', title: 'Alpha', added_at: 2 },
          { url: 'https://example.com/beta', title: 'Beta', folder: 'Work', added_at: 3 },
        ],
      });
    });
    await page.locator('#bookmark-sort').selectOption('title');
    assert.deepEqual(await page.locator('#bookmark-list .library-open').allTextContents(), ['Alpha','Beta']);
    await page.locator('#bookmark-folder-filter').selectOption('folder:Work');
    assert.equal(await page.locator('#bookmark-list .library-open').textContent(), 'Beta');
    await page.getByRole('button', { name: 'Редактировать', exact: true }).click();
    await page.locator('#bookmark-title').fill('Edited');
    await page.locator('#bookmark-destination').selectOption('');
    await page.locator('#bookmark-editor button[type=submit]').click();
    assert.deepEqual(await page.evaluate(() => sent.at(-1)),
      { action: 'bookmark_update', url: 'https://example.com/beta', title: 'Edited', folder: null, fields: ['title','folder'] });
    await page.locator('#bookmark-folder-delete').click();
    assert.deepEqual(await page.evaluate(() => sent.at(-1)), { action: 'bookmark_folder', previous: 'Work' });
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    // A valid, whitespace-heavy bookmark export must fit the native message
    // ceiling after serialization, not just the file picker's byte check.
    const anchor = '<a href="https://fixture.example/">Пример</a>';
    const limit = 1_500_000;
    const fixture = Buffer.concat([Buffer.from(anchor), Buffer.alloc(limit - Buffer.byteLength(anchor), 10)]);
    const uploads = () => page.evaluate(() => sent.filter(m => m.action === 'import_bookmarks'));
    const fileInput = page.locator('#bookmark-file');
    await fileInput.setInputFiles({ name: 'bookmarks.html', mimeType: 'text/html', buffer: fixture });
    await page.waitForFunction(() => sent.some(m => m.action === 'import_bookmarks'));
    const [uploaded] = await uploads();
    assert(Buffer.byteLength(JSON.stringify(uploaded)) <= 2_100_000, 'serialized import exceeds native IPC bound');
    assert.deepEqual(Buffer.from(uploaded.html_base64, 'base64'), fixture);
    await fileInput.setInputFiles({ name: 'large.html', mimeType: 'text/html', buffer: Buffer.alloc(limit + 1) });
    assert.equal((await uploads()).length, 1, 'oversized file must not enter IPC');
    await fileInput.setInputFiles({ name: 'invalid.html', mimeType: 'text/html', buffer: Buffer.from([0xff]) });
    await page.waitForFunction(() => document.querySelector('#bookmark-file').value === '');
    assert.equal((await uploads()).length, 1, 'malformed UTF-8 must not enter IPC');
    const bomFixture = Buffer.concat([Buffer.from([0xef,0xbb,0xbf]), Buffer.from(anchor)]);
    await fileInput.setInputFiles({ name: 'bom.html', mimeType: 'text/html', buffer: bomFixture });
    await page.waitForFunction(() => sent.filter(m => m.action === 'import_bookmarks').length === 2);
    assert.deepEqual(Buffer.from((await uploads())[1].html_base64, 'base64'), bomFixture);

    assert.deepEqual(errors, []);
    console.log('PASS: download controls, filtering and open-folder command; bookmark sorting, editing and folders');
  } finally {
    await browser.close();
  }
}

run().catch(error => { console.error(error); process.exitCode = 1; });
