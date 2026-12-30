const { chromium }=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const {execFileSync}=require('node:child_process');
const fixture=require('./rust-fixture.cjs');
const toolbar=fs.readFileSync('ui/toolbar.html','utf8')
  .replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
const library=fs.readFileSync('ui/library.html','utf8');
const base={tabs:[{id:1,title:'Example'}],active:0,live_ids:[1],url:'https://example.test/',window_count:1,current_workspace:0};
const mark={url:'https://example.test/alpha',title:'Alpha',folder:'Work',added_at:1};
const marks={folders:['Work','Archive'],items:[mark,{url:'https://example.test/beta',title:'Beta',added_at:2}]};
const download=(id,status,progress)=>({id,name:'fixture-'+id+'.zip',source:'https://example.test/'+id,status,has_folder:true,
  progress:{received:50,total:100,...progress}});
const entries=[
  download(1,'running',{can_pause:true,can_cancel:true}),
  download(2,'paused',{can_resume:true,can_cancel:true}),
  download(3,'interrupted',{can_resume:true,can_cancel:true}),
  download(4,'cancelled',{}),
  download(5,'completed',{}),
];
const latest=(page,action)=>page.evaluate(action=>sent.filter(m=>m.action===action).at(-1),action);
const count=(page,action)=>page.evaluate(action=>sent.filter(m=>m.action===action).length,action);
async function update(page,patch){await page.evaluate(patch=>window.browserUpdate({...state,...patch}),patch);}
async function openMarks(page,data=marks){
  await page.evaluate(data=>{window.openPanel('bookmarks-manager');window.bookmarkManagerUpdate(data);},data);
}
async function messages(page,data){await page.evaluate(data=>window.bookmarkManagerUpdate(data),data);}
async function editAlpha(page){
  const row=page.locator('#bookmark-list .library-record').filter({has:page.getByRole('button',{name:'Alpha',exact:true})});
  const edit=row.getByRole('button',{name:'Редактировать',exact:true});
  await edit.click();
  return edit;
}
async function downloadsFilter(page){
  await page.evaluate(entries=>{window.openPanel('downloads-manager');window.downloadManagerUpdate(entries);},entries);
  const visibleIds=()=>page.locator('#download-list .library-record:visible').evaluateAll(rows=>rows.map(row=>Number(row.dataset.downloadId)));
  await page.locator('#download-filter').selectOption('live');
  assert.deepEqual(await visibleIds(),[1,2],'interrupted resumable is not an active transfer');
  await page.locator('#download-filter').selectOption('stopped');
  assert.deepEqual(await visibleIds(),[3,4],'all and only interrupted/cancelled belong in stopped');
  const resumable=page.locator('[data-download-id="3"]');
  assert(await resumable.getByRole('button',{name:'Возобновить'}).isVisible());
  assert(await resumable.getByRole('button',{name:'Отменить загрузку'}).isVisible());
  await resumable.getByRole('button',{name:'Возобновить'}).click();
  assert.deepEqual(await latest(page,'download_control'),{action:'download_control',id:3,operation:'resume'});
}
async function downloadsFilenameSearch(page){
  // 250 UTF-16 code units: valid as a Windows filename, but longer than the visible label.
  const name='a'.repeat(159)+'-отчёт-'+'z'.repeat(80)+'.zip';
  const caption=name.slice(0,159)+'…'+name.slice(-80);
  const item={...entries[0],name:caption,search_name:name};
  const regular={...entries[1],name:'cafe\u0301.pdf'};
  await page.evaluate(items=>{window.openPanel('downloads-manager');window.downloadManagerUpdate(items);},[item,regular]);
  const search=page.locator('#download-search'), visible=page.locator('#download-list .library-record:visible');
  for(const [query,expected] of [[name,[1]],['ОТЧЕ\u0308Т',[1]],['CAFÉ',[2]],['cafe.pdf',[]]]){
    await search.fill(query);
    assert.deepEqual(await visible.evaluateAll(rows=>rows.map(row=>Number(row.dataset.downloadId))),expected);
  }
  await search.fill('');
  assert.equal(await page.locator('[data-download-id="1"] .library-record-title').textContent(),caption);
  assert.equal(await count(page,'download_control'),0);
  assert.equal(await count(page,'download_folder'),0);
}
async function downloadsFocus(page){
  const running=entries[0],paused={...running,status:'paused',progress:{...running.progress,can_pause:false,can_resume:true}};
  await page.evaluate(entry=>{window.openPanel('downloads-manager');window.downloadManagerUpdate([entry]);},running);
  const row=page.locator('[data-download-id="1"]');
  await row.getByRole('button',{name:'Пауза',exact:true}).focus();
  await page.keyboard.press('Enter');
  assert.deepEqual(await latest(page,'download_control'),{action:'download_control',id:1,operation:'pause'});
  await page.evaluate(entry=>window.downloadManagerUpdate([entry]),paused);
  assert(await row.getByRole('button',{name:'Возобновить'}).evaluate(el=>el===document.activeElement),'focused Pause is replaced by Resume');
  await page.keyboard.press('Enter');
  assert.deepEqual(await latest(page,'download_control'),{action:'download_control',id:1,operation:'resume'});
  await page.evaluate(entry=>window.downloadManagerUpdate([entry]),running);
  assert(await row.getByRole('button',{name:'Пауза',exact:true}).evaluate(el=>el===document.activeElement),'focused Resume is replaced by Pause');
  await page.evaluate(entry=>window.downloadManagerUpdate([{...entry,status:'completed',progress:{received:100,total:100}}]),running);
  assert(await row.getByRole('button',{name:'Открыть папку'}).evaluate(el=>el===document.activeElement),'completion keeps focus on a surviving action');
  await page.evaluate(()=>window.downloadManagerUpdate([]));
  assert.equal(await page.evaluate(()=>document.activeElement.id),'download-search','removed row yields focus to search');
  await page.evaluate(entry=>window.downloadManagerUpdate([entry]),running);
  assert.equal(await page.evaluate(()=>document.activeElement.id),'download-search','fresh progress must not take unrelated search focus');
}
async function bookmarkDeleted(page){
  await openMarks(page);
  await editAlpha(page);
  await page.locator('#bookmark-title').fill('Unsaved rename');
  await messages(page,{folders:marks.folders,items:marks.items.slice(1)});
  assert(await page.locator('#bookmark-editor').isHidden(),'an editor for a removed bookmark must close');
  assert.equal(await page.evaluate(()=>document.activeElement.id),'bookmarks-search');
  assert.equal(await count(page,'bookmark_update'),0);
}
async function bookmarkDestination(page){
  await openMarks(page);
  await editAlpha(page);
  await page.locator('#bookmark-title').fill('Unsaved rename');
  await page.locator('#bookmark-destination').selectOption('Archive');
  await messages(page,{folders:[...marks.folders,'Unrelated'],items:marks.items.map(item=>item===mark?item:{...item,title:'Beta updated'})});
  assert.equal(await page.locator('#bookmark-title').inputValue(),'Unsaved rename');
  assert.equal(await page.locator('#bookmark-destination').inputValue(),'Archive','same-manager folder update keeps valid selection');
  await messages(page,{folders:['Work'],items:marks.items});
  assert.equal(await page.locator('#bookmark-title').inputValue(),'Unsaved rename','unrelated folder change must retain the title draft');
  assert.equal(await page.locator('#bookmark-destination').inputValue(),'Archive','disappearing destination must not silently become root');
  assert.equal(await page.locator('#bookmark-destination').evaluate(el=>el.validity.valid),false);
  assert(await page.locator('#bookmark-editor-status').isVisible());
  await page.locator('#bookmark-editor button[type=submit]').click();
  assert.equal(await count(page,'bookmark_update'),0,'stale destination cannot move the bookmark');
  await page.locator('#bookmark-destination').selectOption('');
  assert(await page.locator('#bookmark-editor-status').isHidden());
  await page.locator('#bookmark-editor button[type=submit]').click();
  assert.deepEqual(await latest(page,'bookmark_update'),{action:'bookmark_update',url:mark.url,title:'Unsaved rename',folder:null,fields:['title','folder']});
}
async function bookmarkEditorFocus(page){
  await openMarks(page);
  const edit=await editAlpha(page);
  await page.locator('#bookmark-edit-cancel').focus();
  await page.keyboard.press('Enter');
  assert(await page.locator('#bookmark-editor').isHidden());
  assert(await edit.evaluate(el=>el===document.activeElement),'Cancel must restore focus to the edit trigger');
  await edit.click();
  await page.locator('#bookmark-title').fill('Edited');
  await page.locator('#bookmark-editor button[type=submit]').focus();
  await page.keyboard.press('Enter');
  assert(await edit.evaluate(el=>el===document.activeElement),'Save must restore focus to the edit trigger');
  assert.deepEqual(await latest(page,'bookmark_update'),{action:'bookmark_update',url:mark.url,title:'Edited',folder:'Work',fields:['title']});
  // Reconciliation may reorder an actual focused row, but unrelated list updates must preserve keyboard focus.
  await messages(page,{folders:marks.folders,items:marks.items.map(item=>item.url===mark.url?{...item,added_at:5}:item)});
  assert(await edit.evaluate(el=>el===document.activeElement));
}
async function bookmarkDestinationEnglish(page){
  await openMarks(page);
  await page.locator('#bookmark-list .library-record').filter({has:page.getByRole('button',{name:'Alpha',exact:true})})
    .getByRole('button',{name:'Edit',exact:true}).click();
  await page.locator('#bookmark-destination').selectOption('Archive');
  await messages(page,{folders:['Work'],items:marks.items});
  const status=page.locator('#bookmark-editor-status');
  assert.equal(await status.textContent(),'The selected folder is unavailable. Choose a folder again.');
  assert.equal(await page.locator('#bookmark-destination').getAttribute('aria-invalid'),'true');
  await page.locator('#bookmark-editor button[type=submit]').click();
  assert.equal(await count(page,'bookmark_update'),0);
  await page.locator('#bookmark-destination').selectOption('Work');
  assert(await status.isHidden());
  assert.equal(await page.locator('#bookmark-destination').getAttribute('aria-invalid'),null);
  await page.locator('#bookmark-editor button[type=submit]').click();
  assert.deepEqual(await latest(page,'bookmark_update'),{action:'bookmark_update',url:mark.url,title:mark.title,folder:'Work',fields:[]});
  // History template uses the exact same already localized no-match sentence as Settings.
  assert.equal(await page.locator('#settings-empty').textContent(),'No matches. Try another word.');
}
async function bookmarkServiceClose(page){
  const tabs=[base.tabs[0],{id:4,title:'Bookmarks'}];
  await update(page,{tabs,active:1,url:'literust://bookmarks',service_panel:'bookmarks-manager',settings_tab:false});
  await messages(page,marks);
  await editAlpha(page);
  await page.locator('#bookmark-title').fill('keep while just changing tab');
  await update(page,{active:0,url:base.url,service_panel:null});
  await update(page,{active:1,url:'literust://bookmarks',service_panel:'bookmarks-manager'});
  await messages(page,marks);
  assert.equal(await page.locator('#bookmark-title').inputValue(),'keep while just changing tab');
  assert(await page.locator('#bookmark-editor').isVisible(),'temporary same-context tab switch retains draft');
  await page.locator('#bookmarks-manager .close-panel').click();
  assert.deepEqual(await latest(page,'close_tab'),{action:'close_tab',index:1,tab_id:4});
  await update(page,{tabs:base.tabs,active:0,url:base.url,service_panel:null});
  await update(page,{tabs:[base.tabs[0],{id:5,title:'Bookmarks'}],active:1,url:'literust://bookmarks',service_panel:'bookmarks-manager'});
  await messages(page,marks);
  assert(await page.locator('#bookmark-editor').isHidden(),'closed manager cannot revive a previous tab draft');
  assert.equal(await count(page,'bookmark_update'),0);
}
const longAddress='https://example.test/'+ 'verylong'.repeat(100);
const historyEntries='<a class="entry" href="https://example.test/one" title="https://example.test/one"><span class="entry-text"><strong>Alpha</strong><small>https://example.test/one</small></span><span class="tag">↗</span></a>'+
  '<a class="entry" href="'+longAddress+'" title="'+longAddress+'"><span class="entry-text"><strong>Beta</strong><small>'+longAddress+'</small></span><span class="tag">↗</span></a>';
const history=(entries)=>library.replace('__TITLE__','История').replace('__LEAD__','Сохранённые посещения').replace('<!-- ENTRIES -->',entries);
async function historyEmpty(page){
  await page.setContent(history(historyEntries));
  const noMatch=page.locator('#filter-empty');
  assert.equal(await noMatch.count(),1,'history search must expose a filtered empty state');
  assert(await noMatch.isHidden());
  await page.locator('#filter').fill('not found');
  assert.equal(await page.locator('.entry:visible').count(),0);
  assert(await noMatch.isVisible());
  assert.equal(await noMatch.getAttribute('role'),'status');
  await page.locator('#filter').fill('Beta');
  assert.equal(await page.locator('.entry:visible').count(),1);
  assert(await noMatch.isHidden());
  await page.locator('#filter').fill('');
  assert.equal(await page.locator('.entry:visible').count(),2);
  assert(await noMatch.isHidden());
  await page.goto('about:blank');
  await page.setContent(history('<div class="empty">Здесь пока ничего нет</div>'));
  await page.locator('#filter').fill('not found');
  assert(await page.locator('.empty').filter({hasText:'Здесь пока ничего нет'}).isVisible());
  assert(await page.locator('#filter-empty').isHidden(),'truly empty library stays distinct from a filtered result');
}
async function historyURL(page){
  await page.setViewportSize({width:280,height:400});
  await page.setContent(history(historyEntries));
  const url=page.locator('.entry').last().locator('small');
  assert(await url.evaluate(el=>el.scrollWidth>el.clientWidth),'long synthetic address is actually clipped');
  assert.equal(await url.evaluate(el=>getComputedStyle(el).textOverflow),'ellipsis','clipped URL must visibly indicate truncation');
  assert.equal(await page.locator('.entry').last().getAttribute('title'),longAddress);
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),'history in narrow split-sized viewport must not overflow');
}
(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  let failed=0;
  try {
    const english=process.env.LITERUST_CONTROLS_FIXTURE_EXE?execFileSync(process.env.LITERUST_CONTROLS_FIXTURE_EXE,['en'],{encoding:'utf8'}):fixture('security_controls','en');
    for(const [name,run] of Object.entries({downloadsFilter,downloadsFilenameSearch,downloadsFocus,bookmarkDeleted,bookmarkDestination,bookmarkEditorFocus,bookmarkServiceClose,historyEmpty,historyURL,bookmarkDestinationEnglish})){
      const page=await browser.newPage({viewport:{width:690,height:400},offline:true,reducedMotion:'reduce'});
      const errors=[];page.on('pageerror',err=>errors.push(err.message));
      page.setDefaultTimeout(5000);
      try {
        await page.setContent(name==='bookmarkDestinationEnglish'?english:toolbar);
        await page.evaluate(base=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};window.browserUpdate(base)},base);
        await run(page);
        assert.deepEqual(errors,[]);
        console.log('PASS:',name);
      } catch(error){failed++;console.error('FAIL:',name,error.message);}
      finally{await page.close();}
    }
  }finally{await browser.close();}
  if(failed)process.exitCode=1;else console.log('PASS: history filter, bookmark editor context, download status and keyboard focus');
})().catch(err=>{console.error(err);process.exitCode=1});
