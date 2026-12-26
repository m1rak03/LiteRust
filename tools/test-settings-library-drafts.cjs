'use strict';
// Native LiteRust relays the shared profile to every window after a write.
// Exercise the same received snapshots and emitted commands with actual controls.
const assert=require('node:assert/strict');
const fs=require('node:fs');
const {chromium}=require('playwright');
const source=fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
const base={tabs:[{id:1,title:'Example'}],active:0,live_ids:[1],url:'https://example.test/',current_profile:'main',current_workspace:0};
const prefs={language:'ru',home_url:'https://old.test/',startup:'restore',background_links:false,history_enabled:true,zoom_percent:100};
const bm={url:'https://example.test/one',title:'Original',folder:'Work',added_at:1};
const marks={folders:['Work','Archive'],items:[bm]};
async function windowPage(browser){
  const p=await browser.newPage({viewport:{width:980,height:760},offline:true,reducedMotion:'reduce'});
  await p.setContent(source);
  await p.evaluate(({base,prefs})=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};window.browserUpdate({...base,browser_settings:prefs});},{base,prefs});
  return p;
}
async function browserSettings(p){
  await p.evaluate(()=>window.openPanel('settings'));
  await p.locator('[data-settings-category=browser]').click();
}
const last=(p,action)=>p.evaluate(action=>sent.filter(c=>c.action===action).at(-1),action);
async function updatePrefs(p,value){await p.evaluate(value=>window.browserUpdate({...state,browser_settings:value}),value);}
async function editBookmark(p){
  await p.evaluate(data=>{window.openPanel('bookmarks-manager');window.bookmarkManagerUpdate(data);},marks);
  await p.locator('#bookmark-list').getByRole('button',{name:'Редактировать',exact:true}).click();
}
async function deliverBookmark(p,edit){
  await p.evaluate(data=>window.bookmarkManagerUpdate(data),{...marks,items:[{...bm,...edit}]});
}
async function prefsAcrossWindows(a,b){
  await browserSettings(a);await browserSettings(b);
  await a.locator('#browser-home_url').fill('https://draft.test/');
  await b.locator('#browser-history_enabled').uncheck();
  await b.locator('#save-browser-settings').click();
  const updated=(await last(b,'set_browser_settings')).value;
  assert.equal(updated.history_enabled,false);
  await updatePrefs(a,updated);
  assert.equal(await a.locator('#browser-home_url').inputValue(),'https://draft.test/');
  assert.equal(await a.locator('#browser-history_enabled').isChecked(),false,'an untouched field reflects the shared profile while drafting');
  await a.locator('#save-browser-settings').click();
  assert.deepEqual((await last(a,'set_browser_settings')).value,{...updated,home_url:'https://draft.test/'},'saving only one field must not undo the other window’s history choice');
}
async function prefsRevertedOrMatched(a){
  await browserSettings(a);
  await a.locator('#browser-home_url').fill('https://draft.test/');
  await a.locator('#browser-home_url').fill(prefs.home_url);
  assert(await a.locator('#settings-pending').isHidden(),'manually reverting suppresses the dirty warning');
  await a.locator('#browser-background_links').check();
  await updatePrefs(a,{...prefs,background_links:true});
  assert(await a.locator('#settings-pending').isHidden(),'peer accepted the same value; the draft is no longer different');
  await updatePrefs(a,{...prefs,home_url:'https://new.test/'});
  assert.equal(await a.locator('#browser-home_url').inputValue(),'https://new.test/');
  assert.equal(await a.locator('#browser-background_links').isChecked(),false);
  assert.equal(await last(a,'set_browser_settings'),undefined);
}
async function bookmarkTitleAcrossWindows(a,b){
  await editBookmark(a);await editBookmark(b);
  await a.locator('#bookmark-title').fill('My title');
  await b.locator('#bookmark-destination').selectOption('Archive');
  await b.locator('#bookmark-editor button[type=submit]').click();
  const peer=await last(b,'bookmark_update');
  await deliverBookmark(a,{folder:peer.folder,title:peer.title});
  assert.equal(await a.locator('#bookmark-title').inputValue(),'My title');
  assert.equal(await a.locator('#bookmark-destination').inputValue(),'Archive','untouched folder must follow a peer move');
  await a.locator('#bookmark-editor button[type=submit]').click();
  assert.deepEqual(await last(a,'bookmark_update'),{action:'bookmark_update',url:bm.url,title:'My title',folder:'Archive'});
}
async function bookmarkFolderAcrossWindows(a,b){
  await editBookmark(a);await editBookmark(b);
  await a.locator('#bookmark-destination').selectOption('Archive');
  await b.locator('#bookmark-title').fill('New shared title');
  await b.locator('#bookmark-editor button[type=submit]').click();
  const peer=await last(b,'bookmark_update');
  await deliverBookmark(a,{folder:peer.folder,title:peer.title});
  assert.equal(await a.locator('#bookmark-title').inputValue(),'New shared title','untouched title must follow a peer rename');
  assert.equal(await a.locator('#bookmark-destination').inputValue(),'Archive');
  await a.locator('#bookmark-editor button[type=submit]').click();
  assert.deepEqual(await last(a,'bookmark_update'),{action:'bookmark_update',url:bm.url,title:'New shared title',folder:'Archive'});
}
(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  let failed=0;
  try{
    for(const run of [prefsAcrossWindows,prefsRevertedOrMatched,bookmarkTitleAcrossWindows,bookmarkFolderAcrossWindows]){
      const a=await windowPage(browser),b=await windowPage(browser);
      try{await run(a,b);console.log('PASS:',run.name);}
      catch(e){failed++;console.error('FAIL:',run.name,e.message);}
      finally{await a.close();await b.close();}
    }
  }finally{await browser.close();}
  if(failed)process.exitCode=1;
})().catch(err=>{console.error(err);process.exitCode=1;});
