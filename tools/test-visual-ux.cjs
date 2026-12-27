const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');
const fixture = require('./rust-fixture.cjs');

const filename = 'W'.repeat(100) + '.zip';
const longUrl = 'https://example.test/' + 'long'.repeat(65);
const folder = 'W'.repeat(60);
const groupName = 'W'.repeat(40);
const base = {
  tabs: Array.from({length: 8}, (_, i) => ({
    id: i + 1, title: 'Long'.repeat(65) + i, ...(i < 3 ? {group: 8} : {}),
  })),
  active: 0, live_ids: [1, 2], url: longUrl,
  site_host: 'example.test', network_blocking: true, site_adblock_exception: false,
  appearance: {design: 0, theme: 10}, customization: {font_size: 16},
  window_count: 1, current_workspace: 2,
  workspaces: [{id: 2, name: folder}],
  tab_groups: [{id: 8, title: groupName, color: 'teal', pinned: false, collapsed: false}],
};
const entries = [
  {id: 1, name: filename, source: longUrl, has_folder: true, status: 'running',
    progress: {received: 0, total: null, can_pause: true, can_cancel: true}},
  {id: 2, name: 'long'.repeat(65)+'.zip', source: longUrl, has_folder: true, status: 'completed',
    progress: {received: 0, total: 0}},
  {id: 3, name: 'known.zip', source: longUrl, has_folder: true, status: 'running',
    progress: {received: 20, total: 100, can_pause: true, can_cancel: true}},
];
const bookmarks = {
  folders: [folder, 'Empty folder'],
  items: [
    {url: longUrl, title: filename, folder, added_at: 3},
    {url: 'https://example.test/short', title: 'Short', added_at: 1},
  ],
};

async function noHorizontalOverflow(page, selector) {
  const unexpected = await page.locator(selector).evaluateAll(elements => elements
    .filter(e => e.getClientRects().length && e.clientWidth > 0)
    .filter(e => {
      const r = e.getBoundingClientRect();
      return e.scrollWidth > e.clientWidth + 1 || r.x < -1 || r.right > innerWidth + 1;
    })
    .map(e => ({name: e.id || e.className, width: e.clientWidth, scroll: e.scrollWidth})));
  assert.deepEqual(unexpected, [], selector);
}
async function shot(page, name) {
  const target = process.env.LITERUST_VISUAL_TEST_SCREENSHOTS;
  if (!target) return;
  fs.mkdirSync(target, {recursive: true});
  await page.screenshot({path: path.join(target, name + '.png')});
}
// Rebuilding the shortcut rows must not restart keyboard navigation at the first command.
async function checkShortcutFocus(page) {
  const row=page.locator('[data-shortcut="new_window"]');
  const action=i=>row.getByRole('button').nth(i);
  const isFocused=button=>button.evaluate(el=>el===document.activeElement);
  await action(0).focus();
  await page.keyboard.press('Enter');
  assert(await isFocused(action(0)), 'recording must focus Cancel on the same command');
  await page.keyboard.press('Escape');
  assert(await isFocused(action(0)), 'cancelling must return to Edit on the same command');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Control+Shift+y');
  assert.equal(await row.locator('kbd').textContent(), 'Ctrl+Shift+Y');
  assert(await isFocused(action(0)), 'confirming a binding must retain Edit focus');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Tab');
  assert(await isFocused(action(1)), 'Tab during recording must reach Remove on that command');
  await page.keyboard.press('Space');
  assert(await isFocused(action(1)), 'removing a binding must retain its button focus');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Enter');
  assert(await isFocused(action(2)), 'resetting must retain its button focus');
  assert.equal(await row.locator('kbd').textContent(), 'Ctrl+N');
  const search=page.locator('#shortcut-search');
  await search.fill('Ctrl+N');
  await action(1).focus();
  await page.keyboard.press('Enter');
  assert.equal(await row.count(), 0);
  assert(await isFocused(search), 'if the focused command leaves the filtered list, return to search');
  await search.fill('Ctrl+P');
  await page.locator('[data-shortcut="print"]').getByRole('button').nth(1).click();
  assert(!(await isFocused(search)), 'a pointer click must not force focus to the search field');
  await search.fill('');
}
async function runCase(page, language, size) {
  const {w,h,dpr} = size;
  const suffix = [language,w,h,dpr].join('-');
  const ru = language === 'ru';
  const emptyDownloads = ru ? 'Загрузок пока нет.' : 'No downloads yet.';
  const filteredDownloads = ru ? 'Загрузки не найдены.' : 'No downloads found.';
  const emptyBookmarks = ru ? 'Закладок пока нет.' : 'No bookmarks yet.';
  const filteredBookmarks = ru ? 'Закладки не найдены.' : 'No bookmarks found.';
  const unknown = ru ? 'Размер неизвестен' : 'Unknown size';
  const running = ru ? 'Загрузка' : 'Downloading';
  const reset = ru ? 'Сбросить фильтры' : 'Reset filters';

  await page.evaluate(value => {
    window.sent = [];
    window.ipc = {postMessage: message => sent.push(JSON.parse(message))};
    window.browserUpdate(value);
  }, base);
  await noHorizontalOverflow(page, '.controls,.address-wrap,.tabstrip,.window-controls,#window-close,#workspace-switcher');
  await shot(page,'toolbar-'+suffix);

  // The actual 40-character unbroken group title used to push Close outside its dialog.
  const group = page.locator('[data-tab-group-id="8"]');
  await group.click({button:'right'});
  assert.equal(await page.locator('#group-menu-heading').textContent(), groupName);
  await noHorizontalOverflow(page,'#tab-group-menu,.group-menu-title');
  await shot(page,'group-'+suffix);
  await page.locator('#group-menu-close').click();
  assert(await page.locator('#tab-group-menu').isHidden());
  await group.click({button:'right'});
  await page.keyboard.press('Escape');
  assert(await page.locator('#tab-group-menu').isHidden());
  assert(await group.evaluate(e => e === document.activeElement));

  // Short and long names must remain accessible while local filter resets send no IPC.
  await page.evaluate(() => {window.openPanel('bookmarks-manager');window.bookmarkManagerUpdate({items:[],folders:[]});});
  assert.equal(await page.locator('#bookmark-empty').textContent(), emptyBookmarks);
  const markReset=page.locator('#bookmark-reset-filters');
  assert(await markReset.isDisabled());
  assert.equal(await markReset.textContent(), reset);
  await page.evaluate(value => window.bookmarkManagerUpdate(value), bookmarks);
  await page.locator('#bookmark-sort').selectOption('title');
  await noHorizontalOverflow(page,'#bookmarks-manager,#bookmarks-manager .library-body,#bookmarks-manager .library-tools,.library-editor,#bookmark-list .library-record,#bookmark-list .library-record>div');
  assert.equal(await page.locator('#bookmark-list .library-open').filter({hasText:filename}).getAttribute('title'), filename);
  await shot(page,'bookmarks-'+suffix);
  await page.locator('#bookmark-folder-filter').selectOption('folder:Empty folder');
  assert(await page.locator('#bookmark-empty').isVisible());
  assert.equal(await page.locator('#bookmark-empty').textContent(), filteredBookmarks);
  await page.locator('#bookmarks-search').fill('no match');
  const sentBeforeMark = await page.evaluate(() => sent.length);
  await markReset.focus();
  await page.keyboard.press('Enter');
  assert.equal(await page.locator('#bookmark-folder-filter').inputValue(), '');
  assert.equal(await page.locator('#bookmarks-search').inputValue(), '');
  assert.equal(await page.locator('#bookmark-sort').inputValue(), 'title');
  assert.equal(await page.locator('#bookmark-list .library-record:visible').count(),2);
  assert(await markReset.isDisabled());
  assert.equal(await page.evaluate(() => document.activeElement.id), 'bookmarks-search');
  assert.equal(await page.evaluate(() => sent.length), sentBeforeMark);
  // An empty folder does not mean the underlying bookmark database is empty.

  await page.evaluate(() => {window.openPanel('downloads-manager');window.downloadManagerUpdate([]);});
  assert.equal(await page.locator('#download-empty').textContent(), emptyDownloads);
  const downReset=page.locator('#download-reset-filters');
  assert(await downReset.isDisabled());
  assert.equal(await downReset.textContent(), reset);
  await page.evaluate(value => window.downloadManagerUpdate(value), entries);
  const unknownRow = page.locator('[data-download-id="1"]');
  const unknownProgress = unknownRow.locator('progress');
  const zeroRow = page.locator('[data-download-id="2"]');
  const knownRow = page.locator('[data-download-id="3"]');
  assert.equal(await unknownRow.locator('strong').getAttribute('title'), filename);
  assert((await unknownRow.locator('.library-meta').textContent()).includes(running));
  assert((await unknownRow.locator('.library-meta').textContent()).includes(unknown));
  assert((await unknownRow.locator('.library-meta').textContent()).includes('0 B'));
  assert(await unknownProgress.isVisible());
  assert.equal(await unknownProgress.getAttribute('value'), null);
  assert((await zeroRow.locator('.library-meta').textContent()).includes('0 B'));
  assert(!(await zeroRow.locator('progress').isVisible()));
  assert.equal(await knownRow.locator('progress').getAttribute('value'), '20');
  await noHorizontalOverflow(page,'#downloads-manager,#downloads-manager .library-body,#downloads-manager .library-tools,#download-list .library-record,#download-list .library-record>div');
  await shot(page,'downloads-'+suffix);

  // Transition from unknown to known length; return to indeterminate without stale max/value.
  await page.evaluate(value => { value[0].progress.total=80;value[0].progress.received=20;window.downloadManagerUpdate(value); }, entries);
  assert.equal(await unknownProgress.getAttribute('max'),'80');
  assert.equal(await unknownProgress.getAttribute('value'),'20');
  await page.evaluate(value => {value[0].progress.total=null;value[0].progress.received=30;window.downloadManagerUpdate(value);}, entries);
  assert.equal(await unknownProgress.getAttribute('value'),null);
  assert.equal(await unknownProgress.getAttribute('max'),null);
  await page.evaluate(value => {value[0].status='paused';value[0].progress.can_pause=false;value[0].progress.can_resume=true;window.downloadManagerUpdate(value);},entries);
  assert(await unknownProgress.isHidden());
  assert((await unknownRow.locator('.library-meta').textContent()).includes(unknown));
  await page.locator('#download-filter').selectOption('completed');
  await page.locator('#download-search').fill('no result');
  assert(await page.locator('#download-empty').isVisible());
  assert.equal(await page.locator('#download-empty').textContent(), filteredDownloads);
  const sentBeforeDownload=await page.evaluate(()=>sent.length);
  await downReset.focus();
  await page.keyboard.press('Space');
  assert.equal(await page.locator('#download-filter').inputValue(),'all');
  assert.equal(await page.locator('#download-search').inputValue(),'');
  assert.equal(await page.locator('#download-list .library-record:visible').count(),3);
  assert(await downReset.isDisabled());
  assert.equal(await page.evaluate(()=>document.activeElement.id),'download-search');
  assert.equal(await page.evaluate(()=>sent.length),sentBeforeDownload);

  await page.evaluate(()=>window.openPanel('settings'));
  for(const category of ['accounts','appearance','browser','network','performance','privacy','shortcuts','about']){
    const button=page.locator('[data-settings-category="'+category+'"]');
    assert.equal(await button.count(),1,category);
    await button.click();
    await noHorizontalOverflow(page,'#settings,.settings-topbar,.settings-main,.settings-cards,.settings-cards>article');
    if(category==='shortcuts')await checkShortcutFocus(page);
    if(category==='browser'||category==='appearance')await shot(page,'settings-'+category+'-'+suffix);
  }
  await page.keyboard.press('Control+k');
  assert.equal(await page.evaluate(()=>document.activeElement.id),'settings-search');
  await page.evaluate(value => {
    window.openPanel(null);
    window.browserUpdate({...value, split:{panes:[1,2],focus:'first',axis:'horizontal',percent:50,urls:[value.url,value.url]}});
  },base);
  await noHorizontalOverflow(page,'#split-view,.split-actions,.split-addresses,.split-pane');
  await shot(page,'split-'+suffix);
  console.log('PASS:',language,w+'x'+h,'DPR '+dpr);
}

(async()=>{
  const browser=await chromium.launch({headless:true,
    executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  try {
    for(const language of ['ru','en']){
      const html=fixture('security_controls',language);
      for(const size of [{w:690,h:400,dpr:1},{w:1120,h:780,dpr:1},{w:690,h:400,dpr:1.25}]){
        const page=await browser.newPage({viewport:{width:size.w,height:size.h},deviceScaleFactor:size.dpr,
          offline:true,reducedMotion:'reduce'});
        const errors=[];
        page.on('pageerror',e=>errors.push(e.message));
        await page.setContent(html);
        await runCase(page,language,size);
        assert.deepEqual(errors,[]);
        await page.close();
      }
    }
    console.log('PASS: responsive toolbar/Split View/settings, long bookmark/download/group text, keyboard filter resets, empty states and unknown sizes in RU/EN');
  } finally {await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
