const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');

// The transport publishes progress for all rows, including the completed history.
// Count formatting work but use the actual browser's native formatting implementations.
async function checkDownloadFormatting(browser, html) {
  for (const [language,timezoneId] of [['ru','Europe/Moscow'],['en','America/New_York']]) {
    const page=await browser.newPage({viewport:{width:690,height:600},timezoneId,offline:true});
    const errors=[];
    page.on('pageerror',error=>errors.push(error.message));
    try {
      await page.setContent(html);
      const metrics=await page.evaluate(language=>{
        document.documentElement.lang=language;
        window.sent=[];
        window.ipc={postMessage:message=>sent.push(JSON.parse(message))};
        window.openPanel('downloads-manager');
        const number=Intl.NumberFormat,date=Intl.DateTimeFormat,locale=Date.prototype.toLocaleString;
        const counts={number:0,date:0,dateLocale:0};
        Intl.NumberFormat=new Proxy(number,{construct(target,args){counts.number++;return Reflect.construct(target,args)}});
        Intl.DateTimeFormat=new Proxy(date,{construct(target,args){counts.date++;return Reflect.construct(target,args)}});
        Date.prototype.toLocaleString=function(...args){counts.dateLocale++;return locale.apply(this,args)};
        const entries=Array.from({length:72},(_,i)=>({
          id:i+1,name:'Файл '+i+'.zip',source:i===6?'not a URL':'https://fixture.example/'+i,has_folder:i!==3,
          started_at:i===7?0:i===8?8640000000001:1700000000+i*61,
          status:i===0?'running':i===1?'paused':i===2?'interrupted':i===3?'cancelled':'completed',
          progress:{received:i%2?1327:53,total:i===1?null:i===2?-1:i===4?0:2048,
            can_pause:i===0,can_resume:i===1,can_cancel:i<2}
        }));
        entries[4].progress.received=0;entries[5].progress.total=0;
        const labels={running:'Загрузка',paused:'Приостановлено',completed:'Готово',cancelled:'Отменено',interrupted:'Прервано'};
        function size(bytes){
          if(!Number.isFinite(bytes)||bytes<0)return '';
          const units=['B','KiB','MiB','GiB','TiB'],unit=Math.min(Math.floor(Math.log2(Math.max(bytes,1))/10),4);
          return new number(language,{maximumFractionDigits:unit?1:0}).format(bytes/1024**unit)+' '+units[unit];
        }
        function expected(e){
          const p=e.progress,known=Number.isFinite(p.total)&&p.total>=0,received=size(p.received);
          const bytes=known?(p.total===0&&p.received===0?size(0):received+' / '+size(p.total)):
            e.status==='completed'?received:[received,'Размер неизвестен'].filter(Boolean).join(' · ');
          const d=new Date(e.started_at*1000);
          return [labels[e.status],bytes,e.started_at&&Number.isFinite(d.getTime())?locale.call(d,language):'',
            URL.canParse(e.source)?new URL(e.source).hostname:''].filter(Boolean).join(' · ');
        }
        function publish(){
          window.downloadManagerUpdate(structuredClone(entries));
          for(const e of entries){
            const node=document.querySelector('[data-download-id="'+e.id+'"]'),p=e.progress;
            const small=node.querySelector('small'),progress=node.querySelector('progress');
            if(small.textContent!==expected(e)||small.title!==expected(e))throw Error('formatted content mismatch: '+e.id+' '+small.textContent+' expected '+expected(e));
            const known=Number.isFinite(p.total)&&p.total>=0,determinate=known&&p.total>0;
            if(progress.hidden===Boolean(p.can_cancel&&(determinate||(!known&&e.status==='running'))))throw Error('progress visibility');
            if(determinate&&(progress.getAttribute('max')!==String(p.total)||progress.getAttribute('value')!==String(p.received)))throw Error('progress value');
            if(!determinate&&(progress.hasAttribute('max')||progress.hasAttribute('value')))throw Error('indeterminate state');
          }
        }
        publish();const row=document.querySelector('[data-download-id="2"]'),resume=row.querySelector('.library-record-actions button:nth-child(2)');
        resume.focus();
        // Snapshot objects are newly allocated by native JSON in the shipping host.
        counts.number=counts.date=counts.dateLocale=0;sent.length=0;
        for(let i=0;i<16;i++){entries[0].progress.received+=5;publish()}
        const measured={...counts,focus:resume===document.activeElement,
          sameRow:row===document.querySelector('[data-download-id="2"]'),commands:sent.length};
        // Different search, progress state and filter still apply immediately.
        const search=document.getElementById('download-search');
        search.value='Файл 1.zip';search.dispatchEvent(new Event('input'));
        if(document.querySelectorAll('#download-list .library-record:not([hidden])').length!==1)throw Error('search not applied');
        search.value='';search.dispatchEvent(new Event('input'));
        const filter=document.getElementById('download-filter');
        filter.value='live';filter.dispatchEvent(new Event('change'));
        if(document.querySelectorAll('#download-list .library-record:not([hidden])').length!==2)throw Error('filter not applied');
        entries[1].status='completed';entries[1].progress.can_resume=false;entries[1].progress.can_cancel=false;publish();
        if(!row.hidden)throw Error('changed status did not update the filter');
        filter.value='all';filter.dispatchEvent(new Event('change'));
        if(row.hidden||!resume.hidden)throw Error('button state not applied');
        // No formatter survives a render, so a new locale must take effect.
        language=language==='ru'?'en':'ru';document.documentElement.lang=language;publish();
        Intl.NumberFormat=number;Intl.DateTimeFormat=date;Date.prototype.toLocaleString=locale;
        return measured;
      },language);
      console.log('download-format-work '+language+' '+JSON.stringify(metrics));
      assert(metrics.focus&&metrics.sameRow&&metrics.commands===0);
      assert(metrics.number<=32,'a render needs at most one NumberFormat per precision');
      assert.equal(metrics.dateLocale,0,'do not reconstruct a default date formatter per download');
      assert.equal(metrics.date,16,'one DateTimeFormat per render containing dated rows');
      assert.deepEqual(errors,[]);
    } finally { await page.close(); }
  }
}

// The native manager publishes a full snapshot at each progress tick. Updating
// one running item must not reassign all progress bars and hidden action buttons.
async function checkDownloadMutationWork(browser,html){
  for(const language of ['ru','en']){
    const page=await browser.newPage({offline:true,viewport:{width:690,height:600}});
    const errors=[];page.on('pageerror',e=>errors.push(e.message));
    try{
      await page.setContent(html);
      const measured=await page.evaluate(language=>{
        document.documentElement.lang=language;
        window.sent=[];window.ipc={postMessage:m=>sent.push(JSON.parse(m))};
        window.openPanel('downloads-manager');
        // The host's real maximum history is 300 records and sends u64 sizes.
        const entries=Array.from({length:300},(_,i)=>({
          id:i+1,name:'Item '+(i+1)+'.zip',source:'https://fixture.example/'+i,
          status:'completed',started_at:1700000000+i,has_folder:true,
          progress:{received:i===5?0:i===6?18446744073709552000:4096,total:i===6?18446744073709552000:4096,
            can_pause:false,can_resume:false,can_cancel:false}
        }));
        Object.assign(entries[0],{status:'running',progress:{received:50,total:1000,can_pause:true,can_cancel:true,can_resume:false}});
        Object.assign(entries[1],{status:'paused',progress:{received:17,total:null,can_pause:false,can_cancel:true,can_resume:true}});
        Object.assign(entries[2],{status:'interrupted',has_folder:false,progress:{received:0,total:0,can_pause:false,can_cancel:false,can_resume:false}});
        const root=document.getElementById('download-list');
        const get=id=>root.querySelector('[data-download-id="'+id+'"]');
        const buttons=id=>Array.from(get(id).querySelectorAll('button'));
        const bar=id=>get(id).querySelector('progress');
        const publish=()=>window.downloadManagerUpdate(structuredClone(entries));
        function verify(entry){
          const el=get(entry.id),p=entry.progress,progress=bar(entry.id);
          const known=Number.isFinite(p.total)&&p.total>=0,determinate=known&&p.total>0;
          if(el.querySelector('strong').textContent!==entry.name)throw Error('stale title '+entry.id);
          if(determinate){
            if(Number(progress.getAttribute('max'))!==p.total||Number(progress.getAttribute('value'))!==p.received||
               !progress.hasAttribute('value')||!progress.hasAttribute('max')||progress.value!==Math.min(p.total,p.received))
              throw Error('stale determinate value '+entry.id);
          }else if(progress.hasAttribute('max')||progress.hasAttribute('value'))throw Error('indeterminate attribute leak '+entry.id);
          if(progress.hidden===Boolean(p.can_cancel&&(determinate||(!known&&entry.status==='running'))))throw Error('progress hidden '+entry.id);
          if(JSON.stringify(buttons(entry.id).map(b=>b.hidden))!==JSON.stringify([!p.can_pause,!p.can_resume,!p.can_cancel,!entry.has_folder]))
            throw Error('stale actions '+entry.id);
        }
        publish();entries.forEach(verify);
        const pause=buttons(1)[0],row=get(1),oldRows=Array.from(root.children);pause.focus();sent.length=0;
        const observer=new MutationObserver(()=>{});
        observer.observe(root,{attributes:true,attributeFilter:['max','value','hidden'],subtree:true});
        const counts={max:0,value:0,hidden:0},changedRows=new Set();
        for(let j=0;j<16;j++){
          entries[0].progress.received+=7;publish();
          for(const change of observer.takeRecords()){
            counts[change.attributeName]++;
            changedRows.add(change.target.closest('[data-download-id]').dataset.downloadId);
          }
          if(bar(1).value!==entries[0].progress.received)throw Error('live bytes not applied');
        }
        observer.disconnect();
        const metrics={...counts,changedRows:Array.from(changedRows).sort((a,b)=>Number(a)-Number(b)),
          focus:document.activeElement===pause,retained:oldRows.every((r,i)=>root.children[i]===r),messages:sent.length};
        entries.forEach(verify);
        // Exact updates still happen on status, unknown size, clamp, folder, and filter changes;
        // forcing focus restoration onto a live control sends no unrelated command.
        entries[0].status='paused';entries[0].progress.can_pause=false;entries[0].progress.can_resume=true;
        publish();verify(entries[0]);if(document.activeElement!==buttons(1)[1])throw Error('pause->resume did not preserve keyboard context');
        entries[0].status='running';entries[0].progress.can_pause=true;entries[0].progress.can_resume=false;entries[0].progress.total=null;publish();verify(entries[0]);
        entries[0].progress.total=2;publish();verify(entries[0]); // native progress clamps >total
        entries[0].progress.total=1200;publish();verify(entries[0]); // changing total must expose raw prior value
        entries[0].status='completed';entries[0].progress.can_pause=false;entries[0].progress.can_cancel=false;
        publish();verify(entries[0]);if(document.activeElement!==buttons(1)[3])throw Error('completion did not focus folder');
        const filter=document.getElementById('download-filter');
        filter.value='live';filter.dispatchEvent(new Event('change'));
        if(!get(1).hidden||get(2).hidden||document.activeElement.id!=='download-search')throw Error('live filter/focus regression');
        filter.value='all';filter.dispatchEvent(new Event('change'));
        const search=document.getElementById('download-search');search.value='Item 1.zip';search.dispatchEvent(new Event('input'));
        if(Array.from(root.children).filter(el=>!el.hidden).length!==1||get(1).hidden)throw Error('search changed');
        search.value='';search.dispatchEvent(new Event('input'));
        // Hidden panel ignores snapshots already, while the fresh host snapshot when reopening
        // must be rendered immediately. Updates aren't coalesced or retained across panels.
        window.openPanel('bookmarks-manager');
        const closedSnapshot=root.outerHTML;
        entries[0].name='Changed while hidden.zip';entries[0].progress.received=1200;entries[0].has_folder=false;publish();
        if(root.outerHTML!==closedSnapshot)throw Error('hidden panel rendered');
        window.openPanel('downloads-manager');publish();verify(entries[0]);
        if(get(1)!==row||get(1).querySelector('strong').textContent!==entries[0].name)throw Error('reopening lost current snapshot');
        entries.shift();publish();if(get(1))throw Error('removed record still displayed');
        return metrics;
      },language);
      console.log('download-dom-work '+language+' '+JSON.stringify(measured));
      assert(measured.focus&&measured.retained&&measured.messages===0);
      assert.equal(measured.max,0,'unchanged totals must not rewrite native progress attributes');
      assert.equal(measured.value,16,'one changed received value per snapshot');
      assert.equal(measured.hidden,0,'unchanged visibility must not rewrite hidden attributes');
      assert.deepEqual(measured.changedRows,['1']);
      assert.deepEqual(errors,[]);
    }finally{await page.close();}
  }
}

async function run() {
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ viewport: { width: 690, height: 600 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('dialog', dialog => dialog.accept());
    const html = fs.readFileSync('ui/toolbar.html', 'utf8')
      .replace('/* APPEARANCE_SCRIPT */', fs.readFileSync('ui/appearance.js', 'utf8'));
    await checkDownloadFormatting(browser,html);
    await checkDownloadMutationWork(browser,html);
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
