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
    // The native driver selects only this literal tab title with one click;
    // prove the actual toolbar title body cannot trigger the sibling Close.
    // This is Chromium DOM evidence, not a Windows UIA provider claim.
    await page.evaluate(()=>browserUpdate({...state,settings_tab:false,service_panel:null,
      tabs:[{id:1,title:'L22 Source'},{id:2,title:'L22 Popup'},{id:3,title:'L22 A'},{id:4,title:'L22 B'}],
      active:1,url:'http://127.0.0.1/'}));
    const source=page.locator('[data-tab-id="1"]');
    const sourceTitle=source.locator('.tab-title');
    const sourceClose=source.locator('.tab-close');
    assert.equal(await sourceTitle.textContent(),'L22 Source');
    const bounds=await sourceTitle.boundingBox(), closeBounds=await sourceClose.boundingBox();
    assert(bounds&&closeBounds&&bounds.width>=3&&bounds.height>=3);
    assert(bounds.x+bounds.width<=closeBounds.x,'source title and sibling Close overlap');
    const x=bounds.x+bounds.width/2,y=bounds.y+bounds.height/2;
    assert(await page.evaluate(({x,y})=>document.elementFromPoint(x,y)?.closest('.tab-title')?.textContent==='L22 Source',{x,y}));
    await page.evaluate(()=>{sent=[]});
    await page.mouse.click(x,y);
    const selects=await page.evaluate(()=>sent.filter(m=>m.action==='select_tab'||m.action==='close_tab'));
    assert.deepEqual(selects,[{action:'select_tab',index:0,tab_id:1}]);
    console.log('PASS: actual local source-title body chooses exactly source tab, not close; title/close bounds separated.');
    await init(tabs);
    const tab=id=>page.locator('[data-tab-id="'+id+'"]');
    const action=page.locator('#group-related');
    const members=page.locator('#group-related-members');
    const approvals=()=>page.evaluate(()=>sent.filter(m=>m.action==='confirm_link_group'));
    assert.equal(await action.count(),1,'native sibling preview control');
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
