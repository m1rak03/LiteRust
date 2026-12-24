// Real DOM/CSS and keyboard regressions in Chromium using the home templates,
// synthetic profile data and the same translation ordering as src/i18n.rs.
// No sites are opened and no real LiteRust profile is used.
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const {chromium}=require('playwright');
const ui=path.resolve(__dirname,'../ui');
const read=name=>fs.readFileSync(path.join(ui,name),'utf8');

function localize(source,lang){
  if(lang==='ru')return source;
  const dict=new Map();
  for(const line of read('strings.tsv').split(/\r?\n/)){
    const tab=line.indexOf('\t');if(tab<0)continue;
    const ru=line.slice(0,tab),en=line.slice(tab+1);
    if(!ru)continue;
    const choices=dict.get(ru[0])||[];choices.push([ru,en]);dict.set(ru[0],choices);
  }
  for(const choices of dict.values())choices.sort((a,b)=>b[0].length-a[0].length);
  const cyr=c=>!!c&&/[\u0400-\u04ff]/.test(c);
  let result='',prev='';
  for(let i=0;i<source.length;){
    const c=source[i];
    const match=!cyr(prev)&&(dict.get(c)||[]).find(([ru])=>source.startsWith(ru,i)&&!cyr(source[i+ru.length]));
    if(match){result+=match[1];i+=match[0].length;prev='';}
    else{result+=c;i++;prev=c;}
  }
  return result.replace('lang="ru"','lang="en"');
}

const scriptJson=value=>JSON.stringify(value).replace(/[<>&]/g,c=>'\\u'+c.charCodeAt(0).toString(16).padStart(4,'0'));
const ids=['logo','services','clock','date','title','subtitle','search','sites'];
const tiles=[{title:'Synthetic site',url:'https://example.test/'}];
const longUrl='https://example.test/'+('a'.repeat(1900));
const longBookmark={title:'B'.repeat(120),url:longUrl};
function profile(stress=false){
  return {
    widgets:ids.map(id=>({id,span:stress?3:({logo:6,services:6,clock:6,date:6,search:7,sites:5}[id]||12),hidden:false})),
    title_text:stress?'W'.repeat(120):'Baseline',
    subtitle_text:stress?'Q'.repeat(240):'Subtitle',
    tiles:stress?[{title:'T'.repeat(80),url:longUrl}]:structuredClone(tiles)
  };
}
function html(lang,state){
  const template=read('start.html').replace('/* HOME_SCRIPT */',()=>read('home-editor.js'))
    .replace('</head>',()=>'<script>'+read('appearance.js')+'\nwindow.applyAppearance({design:0,theme:0});</script></head>');
  return localize(template,lang)
    .replaceAll('__HOME_JSON__',()=>scriptJson(state))
    .replaceAll('__BOOKMARKS_JSON__',()=>scriptJson([longBookmark]))
    .replaceAll('__HOME_ICONS__','{}').replaceAll('__LOCALE__',lang==='ru'?'ru-RU':'en-US')
    .replaceAll('__HOUR12__','true').replaceAll('__EXTRA_STYLE__','').replaceAll('__CUSTOM_STYLE__','')
    .replaceAll('__SEARCH_NAME__','Synthetic').replaceAll('__PROFILE_NOTE__','Synthetic profile');
}
async function fixture(browser,lang,width,height,state){
  const context=await browser.newContext({viewport:{width,height},offline:true,locale:lang==='ru'?'ru-RU':'en-US',timezoneId:'UTC',reducedMotion:'reduce'});
  await context.route('**/*',route=>route.abort());
  const page=await context.newPage(),errors=[];
  page.on('pageerror',error=>errors.push(error.message));
  await page.setContent(html(lang,state));
  await page.evaluate(()=>{window.sent=[];window.homeSend=x=>{sent.push(JSON.parse(JSON.stringify(x)));return true;};});
  const done=async()=>{assert.deepEqual(errors,[]);await context.close();};
  return {page,done};
}
const assertNoHorizontalOverflow=async(page,selectors)=>{
  const failures=await page.evaluate(selectors=>selectors.flatMap(selector=>[...document.querySelectorAll(selector)].map(e=>({selector,client:e.clientWidth,scroll:e.scrollWidth})).filter(e=>e.client>0&&e.scroll>e.client+1)),selectors);
  assert.deepEqual(failures,[],'Horizontal overflow');
};
const saveCount=page=>page.evaluate(()=>sent.filter(x=>x.action==='save_home').length);
const focusIs=(page,selector)=>page.evaluate(selector=>document.activeElement===document.querySelector(selector),selector);
async function screenshot(page,name){
  if(process.env.HOME_VISUAL_SCREENSHOT_DIR){
    await page.screenshot({path:path.join(process.env.HOME_VISUAL_SCREENSHOT_DIR,name+'.png')});
  }
}
async function layout(browser,lang,width,height){
  const {page,done}=await fixture(browser,lang,width,height,profile(true));
  try{
    assert.equal(await page.locator('html').getAttribute('lang'),lang);
    await assertNoHorizontalOverflow(page,['html','#greeting','.lead','#clock']);
    assert.equal(await page.locator('#greeting').textContent(),'W'.repeat(120));
    assert.equal(await page.locator('.shortcut-label').textContent(),'T'.repeat(80));
    assert(await page.locator('.shortcut-label').evaluate(e=>e.scrollWidth>e.clientWidth));
    // Clock fits the three-column widget on desktop and remains one line.
    assert(await page.locator('#clock').evaluate(e=>e.offsetHeight<=parseFloat(getComputedStyle(e).fontSize)*1.3));
    await page.locator('#home-edit-toggle').click();
    assert(await focusIs(page,'#home-save'));
    assert.equal(await page.locator('#home-edit-toggle').getAttribute('aria-expanded'),'true');
    assert.equal(await page.locator('#home-discard').textContent(),lang==='ru'?'Отказаться от черновика':'Discard draft');
    assert(await page.locator('#home-discard').isDisabled());
    await assertNoHorizontalOverflow(page,['html','#home-editor','#home-editor-content','.home-editor-row']);
    const status=await page.locator('#home-status').boundingBox();
    const editor=await page.locator('#home-editor').boundingBox();
    assert(status&&editor&&status.y>=editor.y&&status.y+status.height<=editor.y+editor.height+1,'Status remains visible outside scrolling controls');

    // Enter opens the focused quick-site edit control; all background controls
    // are inert until Escape or another explicit dismissal.
    await page.locator('.tile-edit').first().focus();
    await page.keyboard.press('Enter');
    assert(await page.locator('#tile-dialog').isVisible());
    assert(await focusIs(page,'#tile-title'));
    assert(await page.evaluate(()=>document.querySelector('main').inert&&document.querySelector('footer').inert&&document.querySelector('#home-editor').inert));
    assert.equal(await page.locator('#tile-url').inputValue(),longUrl);
    await assertNoHorizontalOverflow(page,['#tile-dialog','.tile-dialog-actions']);
    const dialog=await page.locator('#tile-dialog').boundingBox();
    assert(dialog&&dialog.x>=0&&dialog.y>=0&&dialog.x+dialog.width<=width+1&&dialog.y+dialog.height<=height+1);
    await page.locator('#tile-cancel').focus();
    await page.keyboard.press('Tab');assert(await focusIs(page,'#tile-bookmark'));
    await page.keyboard.press('Shift+Tab');assert(await focusIs(page,'#tile-cancel'));
    await screenshot(page,lang+'-'+width+'x'+height+'-dialog');
    await page.keyboard.press('Escape');
    assert(await page.locator('#tile-dialog').isHidden());
    assert(await focusIs(page,'.tile-edit'),'Focus returns to the tile that opened the dialog');
    assert(await page.evaluate(()=>!document.querySelector('main').inert&&!document.querySelector('footer').inert&&!document.querySelector('#home-editor').inert));
    if(width>760){
      await page.locator('[data-widget=clock] .widget-resize').focus();
      await page.keyboard.press('Enter');
      assert(await focusIs(page,'#home-span'),'Keyboard resize handle reaches the width slider');
    }
    assert.equal(await saveCount(page),0,'Opening/cancelling a tile dialog must not save');
  } finally {await done();}
  console.log('PASS geometry, modal focus and keyboard '+lang+' '+width+'x'+height);
}
async function draft(browser,lang){
  const original=profile();
  const {page,done}=await fixture(browser,lang,1120,780,original);
  try{
    const open=()=>page.locator('#home-edit-toggle').click();
    const change=async value=>{await page.locator('#home-title').fill(value);await page.locator('#home-title').press('Tab');};
    await open();await change('Local draft');
    assert.equal(await page.locator('#greeting').textContent(),'Local draft');
    assert(await page.locator('#home-discard').isEnabled());
    const newer=structuredClone(original);newer.title_text='Remote confirmed title';newer.tiles.push({title:'Remote quick site',url:'https://two.example.test/'});
    await page.evaluate(value=>window.homeSync(value,true),newer);
    assert.equal(await page.locator('#greeting').textContent(),'Local draft','Incoming sync preserves active draft');
    assert.equal(await page.locator('#home-status').textContent(),lang==='ru'?'Черновик отличается от состояния профиля. Сохраните или отмените несохранённые изменения.':'The draft differs from the profile. Save or discard unsaved changes.');
    await page.locator('#home-discard').click();
    assert(await page.locator('#home-editor').isHidden());
    assert(await focusIs(page,'#home-edit-toggle'));
    assert.equal(await page.locator('#greeting').textContent(),newer.title_text);
    assert.equal(await page.locator('.shortcut-label').count(),2);
    assert.deepEqual(await page.evaluate(()=>window.homeState),newer);
    assert.equal(await saveCount(page),0,'Discard never sends a save');
    await open();
    assert(await page.locator('#home-discard').isDisabled());
    assert(await page.locator('#home-undo').isDisabled());
    await change('Submitted');
    await page.locator('#home-save').click();
    assert.equal(await saveCount(page),1);
    const submitted=await page.evaluate(()=>sent.filter(x=>x.action==='save_home').at(-1).value);
    await page.evaluate(value=>window.homeSync(value,true),submitted);
    assert(await page.locator('#home-discard').isDisabled(),'A matching acknowledgement changes the baseline');
    await change('Unsaved after submit');
    await page.locator('#home-discard').click();
    assert.equal(await page.locator('#greeting').textContent(),'Submitted');
    assert.equal(await saveCount(page),1,'No additional save or rollback of the confirmed change');
    await open();await change('Already submitted but in flight');
    await page.locator('#home-save').click();
    const inFlight=await page.evaluate(()=>sent.filter(x=>x.action==='save_home').at(-1).value);
    await change('Another unsent draft');
    await page.locator('#home-discard').click();
    assert.equal(await page.locator('#greeting').textContent(),'Submitted');
    await page.evaluate(value=>window.homeSync(value,true),inFlight);
    assert.equal(await page.locator('#greeting').textContent(),'Already submitted but in flight','A late acknowledgement is still applied');
    assert.equal(await saveCount(page),2);
  } finally {await done();}
  console.log('PASS local discard uses confirmed/synced state without profile write '+lang);
}
async function greeting(browser,lang){
  const state=profile();state.title_text='';
  const {page,done}=await fixture(browser,lang,1120,780,state);
  try{
    for(const hour of [2,8,14,20]){
      await page.clock.setFixedTime(new Date(Date.UTC(2026,0,1,hour,0)));
      assert.equal(await page.evaluate(()=>new Date().getHours()),hour);
      await page.evaluate(()=>tick());
      assert.equal(await page.locator('#greeting').textContent(),lang==='ru'?'Новая вкладка':'New tab');
    }
    const custom=structuredClone(state);custom.title_text='Мой заголовок — My title';
    await page.evaluate(value=>window.homeSync(value,true),custom);
    for(const hour of [2,8,14,20]){
      await page.clock.setFixedTime(new Date(Date.UTC(2026,0,1,hour,0)));
      await page.evaluate(()=>tick());
      assert.equal(await page.locator('#greeting').textContent(),custom.title_text);
    }
    assert.equal(await saveCount(page),0,'User-defined title and greeting do not trigger any profile saves');
  } finally {await done();}
  console.log('PASS neutral default title in four day periods; custom title preserved '+lang);
}
async function suggestionAndBookmark(browser,lang){
  const state=profile();
  state.tiles=Array.from({length:23},(_,i)=>({title:'Site '+i,url:'https://example.test/'+i}));
  const {page,done}=await fixture(browser,lang,690,400,state);
  try{
    // Long bookmark titles are fitted to the same 80-codepoint limit as the
    // Rust Dashboard validator, while URL content is preserved.
    await page.locator('#add-quick-site').focus();await page.keyboard.press('Enter');
    await page.locator('#tile-bookmark').selectOption('0');
    assert.equal((await page.locator('#tile-title').inputValue()).length,80);
    assert.equal(await page.locator('#tile-url').inputValue(),longUrl);
    await page.locator('#tile-save').click();
    assert.equal(await page.locator('.tile-wrap').count(),24);
    assert(await page.locator('#add-quick-site').isDisabled());
    assert(await page.evaluate(()=>document.activeElement===Array.from(document.querySelectorAll('.tile-edit')).at(-1)));
    assert.equal(await saveCount(page),1);
    // Extremely long suggestion detail must not push the title out of view.
    const q=page.locator('#q');await q.fill('abc');await q.press('ArrowDown');
    const req=await page.evaluate(()=>sent.filter(x=>x.action==='home_suggest').at(-1).request);
    await page.evaluate(({req,url})=>window.showSuggestions('abc',[{
      action:{kind:'visit',url},title:'L'.repeat(100),detail:url,label:'D'.repeat(240),completion:url
    }],req),{req,url:longUrl});
    assert(await page.locator('#home-suggestions').isVisible());
    await assertNoHorizontalOverflow(page,['html','#home-suggestions','#home-suggestions button']);
    assert(await page.locator('#home-suggestions button span').nth(1).evaluate(e=>e.clientWidth>40));
    await q.press('ArrowDown');await q.press('Enter');
    assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'navigate',value:longUrl});
  } finally {await done();}
  console.log('PASS long bookmark title/URL, 24th tile focus and search suggestions '+lang);
}


// Regression checks use the same rendered templates and bridge as the existing
// visual suite. Peer updates are synthetic host acknowledgements, never IPC.
async function neutralEditorTitle(browser,lang){
  const state=profile();state.title_text='';
  const {page,done}=await fixture(browser,lang,1120,780,state);
  try{
    await page.locator('#home-edit-toggle').click();
    assert.equal(await page.locator('#home-title').getAttribute('placeholder'),lang==='ru'?'Новая вкладка':'New tab','Editor must describe the real default, not the removed automatic greeting');
    assert.equal(await page.locator('#greeting').textContent(),lang==='ru'?'Новая вкладка':'New tab');
  } finally {await done();}
}
async function clockTimer(browser,lang){
  const state=profile();state.title_text='';
  state.widgets.filter(w=>['clock','date'].includes(w.id)).forEach(w=>w.hidden=true);
  const {page,done}=await fixture(browser,lang,1120,780,state);
  try{
    const countTimers=()=>page.evaluate(()=>{
      const previous=window.setTimeout;
      let count=0;
      window.setTimeout=(...args)=>{count++;return previous(...args);};
      try{window.scheduleHomeClock();return count;}finally{window.setTimeout=previous;}
    });
    assert.equal(await countTimers(),0,'Neutral title alone does not require a minute timer');
    const changed=structuredClone(state);changed.widgets.find(w=>w.id==='clock').hidden=false;
    await page.evaluate(value=>window.homeSync(value,true),changed);
    assert.equal(await countTimers(),1,'Showing the clock still schedules the minute update');
  } finally {await done();}
}
async function dirtyToggle(browser,lang){
  const state=profile();
  const {page,done}=await fixture(browser,lang,1120,780,state);
  try{
    const toggle=page.locator('#home-edit-toggle');
    await toggle.click();
    await page.locator('#home-title').fill('Unsubmitted title');
    await page.locator('#home-title').press('Tab');
    await toggle.click();
    assert(await page.locator('#home-editor').isVisible(),'Footer toggle must not hide a dirty unsent draft');
    assert(await focusIs(page,'#home-save'));
    assert.equal(await saveCount(page),0,'Opening/closing toggle never silently saves');
    const peer=structuredClone(state);peer.title_text='Peer title';
    await page.evaluate(value=>window.homeSync(value,true),peer);
    assert.equal(await page.locator('#greeting').textContent(),'Unsubmitted title');
    await page.locator('#home-discard').click();
    assert.equal(await page.locator('#greeting').textContent(),'Peer title');
    await toggle.click();await toggle.click();
    assert(await page.locator('#home-editor').isHidden(),'An unchanged editor can close normally');
    assert.equal(await saveCount(page),0);
  } finally {await done();}
}
async function standaloneAdd(browser,lang){
  const state=profile();
  const {page,done}=await fixture(browser,lang,690,400,state);
  try{
    await page.locator('#add-quick-site').click();
    await page.locator('#tile-title').fill('Typed quick site');
    await page.locator('#tile-url').fill('https://draft.example.test/');
    const peer=structuredClone(state);peer.title_text='Peer title';peer.tiles.unshift({title:'Peer tile',url:'https://peer.example.test/'});
    await page.evaluate(value=>window.homeSync(value,true),peer);
    assert(await page.locator('#tile-dialog').isVisible(),'Peer update must not close the unsaved Add dialog');
    assert.equal(await page.locator('#tile-title').inputValue(),'Typed quick site');
    assert.equal(await page.locator('#tile-url').inputValue(),'https://draft.example.test/');
    assert(await focusIs(page,'#tile-url'),'A harmless peer update must preserve active field');
    assert(await page.evaluate(()=>document.querySelector('main').inert));
    assert.equal(await saveCount(page),0);
    await page.locator('#tile-save').click();
    assert.deepEqual(await page.evaluate(()=>sent.filter(x=>x.action==='save_home').at(-1).value.tiles),[...peer.tiles,{title:'Typed quick site',url:'https://draft.example.test/'}]);
    assert(await page.locator('#tile-dialog').isHidden());
  } finally {await done();}
}
async function standaloneEdit(browser,lang){
  const state=profile();
  state.tiles.push({title:'Second',url:'https://second.example.test/'});
  const {page,done}=await fixture(browser,lang,690,400,state);
  try{
    await page.locator('.tile-edit').first().click();
    await page.locator('#tile-title').fill('Edited original');
    const peer=structuredClone(state);peer.tiles.reverse();
    await page.evaluate(value=>window.homeSync(value,true),peer);
    assert(await page.locator('#tile-dialog').isVisible(),'Unique unchanged tile can follow a peer reorder without losing draft');
    assert.equal(await page.locator('#tile-title').inputValue(),'Edited original');
    assert(await page.locator('#tile-save').isEnabled());
    assert.equal(await saveCount(page),0);
    await page.locator('#tile-save').click();
    assert.deepEqual(await page.evaluate(()=>sent.filter(x=>x.action==='save_home').at(-1).value.tiles),[peer.tiles[0],{title:'Edited original',url:state.tiles[0].url}],'Save must update the original tile, not its old index');
    assert(await focusIs(page,'.tile-wrap:nth-child(2) .tile-edit'));
  } finally {await done();}
}
async function standaloneConflict(browser,lang,duplicate=false){
  const state=profile();
  state.tiles.push(duplicate?structuredClone(state.tiles[0]):{title:'Second',url:'https://second.example.test/'});
  const {page,done}=await fixture(browser,lang,690,400,state);
  try{
    await page.locator('.tile-edit').first().click();
    await page.locator('#tile-title').fill('Draft edit');
    const peer=structuredClone(state);peer.tiles.shift();
    await page.evaluate(value=>window.homeSync(value,true),peer);
    assert(await page.locator('#tile-dialog').isVisible(),'Conflicted edit stays open instead of silently losing draft');
    assert.equal(await page.locator('#tile-title').inputValue(),'Draft edit');
    assert(await page.locator('#tile-save').isDisabled());
    assert(await page.locator('#tile-delete').isDisabled());
    assert.equal(await page.locator('#tile-error').textContent(),lang==='ru'?'Быстрый сайт изменён или удалён в другой вкладке. Закройте окно и откройте его снова.':'The quick site was changed or removed in another tab. Close and reopen the dialog.');
    assert.equal(await saveCount(page),0);
    assert.deepEqual(await page.evaluate(()=>homeState.tiles),peer.tiles);
    await page.keyboard.press('Escape');
    assert(await page.locator('#tile-dialog').isHidden());
    assert(await page.evaluate(()=>!document.querySelector('main').inert));
    assert(await page.evaluate(()=>document.activeElement.matches('.tile-edit,#add-quick-site,#home-edit-toggle')));
  } finally {await done();}
}
async function standaloneCapacity(browser,lang){
  const state=profile();state.tiles=Array.from({length:23},(_,i)=>({title:'Site '+i,url:'https://example.test/'+i}));
  const {page,done}=await fixture(browser,lang,690,400,state);
  try{
    await page.locator('#add-quick-site').click();await page.locator('#tile-title').fill('Kept title');await page.locator('#tile-url').fill('https://draft.example.test/');
    const peer=structuredClone(state);peer.tiles.push({title:'Peer last',url:'https://peer.example.test/'});
    await page.evaluate(value=>window.homeSync(value,true),peer);
    assert(await page.locator('#tile-dialog').isVisible());
    assert.equal(await page.locator('#tile-title').inputValue(),'Kept title');
    assert(await page.locator('#tile-save').isDisabled(),'Do not emit invalid 25th site after a peer add');
    assert.equal(await page.locator('#tile-error').textContent(),lang==='ru'?'Достигнут лимит в 24 быстрых сайта.':'The limit of 24 quick sites has been reached.');
    await page.evaluate(value=>window.homeSync(value,true),state);
    assert(await page.locator('#tile-save').isEnabled(),'Capacity available again without losing draft');
    assert.equal(await page.locator('#tile-error').textContent(),'');
    await page.locator('#tile-save').click();
    assert.equal(await page.evaluate(()=>sent.filter(x=>x.action==='save_home').at(-1).value.tiles.length),24);
    assert.equal(await saveCount(page),1);
  } finally {await done();}
}
async function staleUndo(browser,lang){
  const state=profile();
  const {page,done}=await fixture(browser,lang,690,400,state);
  try{
    await page.locator('#add-quick-site').click();await page.locator('#tile-title').fill('Local saved');await page.locator('#tile-url').fill('https://local.example.test/');await page.locator('#tile-save').click();
    const saved=await page.evaluate(()=>sent.filter(x=>x.action==='save_home').at(-1).value);
    await page.evaluate(value=>window.homeSync(value,true),saved);
    // Matching acknowledgement preserves the user's undo stack.
    await page.locator('#home-edit-toggle').click();assert(await page.locator('#home-undo').isEnabled());await page.locator('#home-edit-toggle').click();
    const peer=structuredClone(saved);peer.tiles.push({title:'Peer tile',url:'https://peer.example.test/'});
    await page.evaluate(value=>window.homeSync(value,true),peer);
    await page.locator('#home-edit-toggle').click();
    assert(await page.locator('#home-undo').isDisabled(),'A previous snapshot cannot undo unrelated authoritative peer changes');
    assert.deepEqual(await page.evaluate(()=>homeState.tiles),peer.tiles);
    assert.equal(await saveCount(page),1);
  } finally {await done();}
}
async function shortSplitEditor(browser,lang){
  // Minimum window 690x400 minus 108px + Split's 64px native toolbar;
  // 315x228 approximates its smaller half at the allowed divider.
  const state=profile();
  const {page,done}=await fixture(browser,lang,315,228,state);
  try{
    await page.locator('#home-edit-toggle').click();
    await page.locator('#home-title').fill('Local draft');
    await page.locator('#home-title').press('Tab');
    const peer=structuredClone(state);peer.title_text='Peer title';
    await page.evaluate(value=>window.homeSync(value,true),peer);
    const geometry=await page.evaluate(()=>{
      const content=document.querySelector('#home-editor-content'),status=document.querySelector('#home-status'),panel=document.querySelector('#home-editor');
      return {content:content.clientHeight,button:document.querySelector('#home-save').offsetHeight,statusInside:status.getBoundingClientRect().bottom<=panel.getBoundingClientRect().bottom};
    });
    assert(geometry.statusInside&&geometry.content>=geometry.button+4,'Status cannot squeeze a complete editor button out of the scrollable region: '+JSON.stringify(geometry));
    await page.locator('#home-save').click();
    assert.equal(await saveCount(page),1);
    await assertNoHorizontalOverflow(page,['html','#home-editor','#home-editor-content']);
  } finally {await done();}
}

async function pendingUndoRelease(browser,lang){
  const state=profile();
  const {page,done}=await fixture(browser,lang,1120,780,state);
  try{
    await page.locator('#home-edit-toggle').click();
    await page.locator('#home-title').fill('Already saved title');
    await page.locator('#home-title').press('Tab');
    await page.locator('#home-save').click();
    const saved=await page.evaluate(()=>sent.filter(x=>x.action==='save_home').at(-1).value);
    await page.evaluate(value=>window.homeSync(value,true),saved);
    await page.locator('#home-undo').click();
    assert(await page.locator('#home-undo').isDisabled(),'Undo history now empty');
    await page.locator('#home-edit-close').click();
    assert(await page.locator('#home-editor').isHidden());
    assert.equal(await saveCount(page),2);
    await page.evaluate(()=>scrollTo(0,0));
    assert.equal(await page.evaluate(()=>window.canReleaseHome()),false,'A changed, unacknowledged dashboard cannot be released even though the editor closed and Undo is empty');
    await page.evaluate(value=>window.homeSync(value,true),state);
    assert.equal(await page.evaluate(()=>window.canReleaseHome()),true,'Matching acknowledgement allows release of the now-clean page');
  } finally {await done();}
}

const contextCases=[
  ['neutral editor title',neutralEditorTitle],['title-only clock idle',clockTimer],['dirty footer toggle',dirtyToggle],
  ['peer update during Add',standaloneAdd],['peer reorder during Edit',standaloneEdit],
  ['peer removal conflict',standaloneConflict],['ambiguous duplicate conflict',(b,l)=>standaloneConflict(b,l,true)],
  ['peer reaches capacity',standaloneCapacity],['stale undo',staleUndo],['short split editor',shortSplitEditor],
  ['pending undo release',pendingUndoRelease]
];

(async()=>{
  const executablePath=process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH||undefined;
  const browser=await chromium.launch({executablePath,headless:true,args:['--disable-dev-shm-usage']});
  try{
    for(const lang of ['ru','en']){
      for(const size of [[1120,780],[690,400],[320,400],[280,280]])await layout(browser,lang,...size);
      await draft(browser,lang);await greeting(browser,lang);await suggestionAndBookmark(browser,lang);
    }
    const failures=[];
    for(const lang of ['ru','en'])for(const [name,test] of contextCases){
      try{await test(browser,lang);console.log('PASS home context '+name+' '+lang);}
      catch(error){failures.push(name+' '+lang);console.error('FAIL home context '+name+' '+lang+': '+error.message);}
    }
    assert.deepEqual(failures,[],'Home context regressions');
    console.log('PASS: offline home visual/keyboard/confirmed-draft suite; synthetic fixtures, no native WebView2 or profile persistence claim.');
  }finally{await browser.close();}
})().catch(err=>{console.error(err);process.exit(1)});
