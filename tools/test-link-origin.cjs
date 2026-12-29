const assert=require('node:assert/strict');
const fs=require('node:fs');
const {chromium}=require('playwright');
(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  try{
    const context=await browser.newContext({offline:true,viewport:{width:690,height:450}});
    const page=await context.newPage();
    await page.setContent(fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8')));
    const preview={window:'18446744073709551010',epoch:'8',selected:'2',members:['3','2']};
    const tabs=[{id:1,title:'Source'},{id:3,title:'<em>Third</em>'},{id:2,title:'Second',link_group:preview},{id:4,title:'Unknown'}];
    const init=async(tabState)=>page.evaluate(tabs=>{
      window.sent??=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
      browserUpdate({...state,tabs,active:0,live_ids:[],url:'',window_count:1});
    },tabState);
    // Fresh --open-url starts with the first-run Accounts panel covering the
    // page WebView. Exercise the real close control, not account-save (which
    // sets a preference but keeps the service tab open).
    await init(tabs);
    await page.evaluate(()=>browserUpdate({...state,settings_tab:false,service_panel:'accounts',active:1,
      tabs:[{id:1,title:'L22 Source'},{id:11,title:'Профили и аккаунты'}],url:'literust://accounts'}));
    const accountClose=page.getByRole('button',{name:'Закрыть',exact:true}).and(page.locator('#accounts-close'));
    assert.equal(await accountClose.count(),1,'unique accessible first-run Accounts Close');
    assert(await accountClose.isVisible());
    await page.evaluate(()=>{sent=[]});
    await accountClose.click();
    assert.deepEqual(await page.evaluate(()=>sent),[{action:'close_tab',index:1,tab_id:11}]);
    await page.evaluate(()=>browserUpdate({...state,settings_tab:false,service_panel:null,tabs:[{id:1,title:'L22 Source'}],active:0,url:'http://127.0.0.1/'}));
    assert(await accountClose.isHidden());
    console.log('PASS: first-run Accounts has one named Close; click requests closing that service tab, not a preference or external account.');
    // Real DOM actions (not Windows UIA). Verify separate ordinary push
    // buttons, exact accessible names and keyboard/mouse action isolation.
    for(const language of ['ru','en'])for(const width of [390,690,1120]){
      await page.setViewportSize({width,height:450});
      await page.evaluate(language=>{
        document.documentElement.lang=language;
        window.browserUpdate({...state,settings_tab:false,service_panel:null,customization:{animations:false},
          tabs:[{id:1,title:'L22 Source'},{id:2,title:'L22 Popup'},{id:3,title:'L22 A'},{id:4,title:'L22 B'}],
          active:1,url:'http://127.0.0.1/'});
      },language);
      const source=page.locator('[data-tab-id="1"]');
      const body=source.getByRole('button',{name:'L22 Source',exact:true});
      const close=source.getByRole('button',{name:(language==='en'?'Close tab: ':'Закрыть вкладку: ')+'L22 Source',exact:true});
      assert.equal(await body.count(),1,'independent literal source push button');
      assert.equal(await close.count(),1,'distinct native close button');
      assert.equal(await body.getAttribute('id'),'tab-body-1');
      assert.equal(await body.getAttribute('aria-pressed'),null,'ordinary select is not a toggle button');
      assert.equal(await source.getAttribute('aria-pressed'),null,'noninteractive tab shell has no toggle state');
      assert.equal(await body.locator('button').count(),0,'no nested interactive button');
      assert.equal(await page.locator('#tab-body-2').getAttribute('aria-current'),'page');
      assert.equal(await body.getAttribute('aria-current'),null);
      await source.scrollIntoViewIfNeeded();
      const b=await body.boundingBox(),c=await close.boundingBox();
      assert(b&&c&&b.width>0&&b.height>0&&c.width>0&&c.height>0);
      assert(b.x+b.width<=c.x,'body and Close never overlap');
      const actions=()=>page.evaluate(()=>sent.filter(m=>['select_tab','close_tab'].includes(m.action)));
      const clear=()=>page.evaluate(()=>{sent=[]});
      await clear();await body.click();
      assert.deepEqual(await actions(),[{action:'select_tab',index:0,tab_id:1}]);
      await clear();await body.focus();await page.keyboard.press('Enter');
      assert.deepEqual(await actions(),[{action:'select_tab',index:0,tab_id:1}]);
      await clear();await page.keyboard.press('Tab');
      assert(await close.evaluate(e=>document.activeElement===e),'keyboard can focus separate Close');
      await page.keyboard.press('Space');
      assert.deepEqual(await actions(),[{action:'close_tab',index:0,tab_id:1}]);
      await clear();await close.click();
      assert.deepEqual(await actions(),[{action:'close_tab',index:0,tab_id:1}]);
      await clear();await body.click({modifiers:['Control']});
      assert.deepEqual(await actions(),[]);
      assert(await source.evaluate(e=>e.classList.contains('group-selected')));
      assert.equal(await body.getAttribute('aria-description'),language==='en'?'Selected for grouping':'Выбрана для группировки');
      await body.click({button:'right'});
      assert(await page.locator('#tab-group-menu').isVisible());
      await page.keyboard.press('Escape');
      assert(await body.evaluate(e=>document.activeElement===e),'context menu restores focus to body');
      await body.click();
      assert.equal(await body.getAttribute('aria-description'),null);
    }
    console.log('PASS: RU/EN at 390/690/1120px: separate body and Close, mouse/keyboard actions, Ctrl grouping state, context-focus restore.');
    await page.evaluate(()=>{document.documentElement.lang='ru';});
    await page.setViewportSize({width:690,height:450});
    // Stable native state has no previews at all; ordinary manual grouping
    // remains available and neither context-menu clicks nor stale redraws
    // expose the experimental related-source action.
    await init(tabs.map(t=>({...t,link_group:null})));
    const tab=id=>page.locator('[data-tab-id="'+id+'"]');
    const action=page.locator('#group-related');
    const members=page.locator('#group-related-members');
    const approvals=()=>page.evaluate(()=>sent.filter(m=>m.action==='confirm_link_group'));
    assert.equal(await action.count(),1,'native sibling preview control');
    await tab(2).click({button:'right'});
    assert(await action.isHidden());
    assert(await page.locator('#group-create').isVisible());
    await page.keyboard.press('Escape');
    assert.deepEqual(await approvals(),[]);
    // The following synthetic fixture tests remain unchanged: they exercise
    // the same renderer when the native diagnostic process emits a preview.
    await init(tabs);
    await tab(4).click({button:'right'});assert(await action.isHidden());await page.keyboard.press('Escape');
    await tab(2).click({button:'right'});await action.click();
    assert.deepEqual(await members.locator('li').allTextContents(), ['<em>Third</em>','Second']);
    assert.equal(await members.locator('em').count(),0);
    assert.deepEqual(await approvals(),[]);
    await page.keyboard.press('Escape');assert.deepEqual(await approvals(),[]);
    await tab(2).click({button:'right'});await action.click();await init(tabs.map(t=>({...t,link_group:null})));
    assert.equal(await page.locator('#tab-group-menu').isHidden(),true);
    assert.deepEqual(await approvals(),[]);
    await init(tabs); await tab(2).click({button:'right'});await action.click();
    await page.locator('#group-title').fill('Research');
    await page.locator('#group-editor button[type=submit]').click();
    assert.deepEqual(await approvals(),[{action:'confirm_link_group',preview,title:'Research',color:'blue'}]);
    assert.equal(await page.evaluate(()=>sent.some(m=>m.action==='tab_group')),false);
    console.log('PASS: unknown hidden, ordered literal preview, explicit confirmation only, stale redraw and Escape do not apply, exact window identity.');
  } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
