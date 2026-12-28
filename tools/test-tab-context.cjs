const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');

const html = fs.readFileSync('ui/toolbar.html','utf8')
  .replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
const urls = ['https://first.example/','https://second.example/','https://third.example/'];
const tabs = urls.map((url,i)=>({id:i+1,title:['First','Second','Third'][i],url}));
const base = {tabs,active:0,live_ids:[1,2,3],url:urls[0],window_count:1,current_workspace:0};

async function update(page, patch){
  await page.evaluate(patch=>window.browserUpdate({...state,...patch}),patch);
}
const last = (page,action)=>page.evaluate(action=>sent.filter(m=>m.action===action).at(-1),action);
async function suggest(page,input,query){
  await input.fill(query);
  await page.waitForFunction(query=>sent.some(m=>m.action==='suggest'&&m.query===query),query);
  const request=await last(page,'suggest');
  const items=[{title:query,detail:'Bing',label:'Search',completion:query,action:{kind:'search',query}}];
  await page.evaluate(({query,items,request})=>window.showSuggestions(query,items,request),{query,items,request:request.request});
  assert.equal(await page.locator('#address-suggestions button:visible').count(),1);
  return {query,items,request:request.request};
}
async function ordinaryAddress(page){
  const input=page.locator('#address');
  const reply=await suggest(page,input,'draft for first tab');
  // Title/metadata updates in the same tab must keep legitimate typing.
  await update(page,{tabs:tabs.map((t,i)=>({...t,title:i===0?'Updated First':t.title}))});
  assert.equal(await input.inputValue(),reply.query);
  assert(await page.locator('#address-suggestions').isVisible());
  // Native tab-selection acknowledgement may arrive before the toolbar loses focus.
  await input.press('Control+PageDown');
  assert.equal((await last(page,'shortcut')).name,'next_tab');
  await update(page,{active:1,url:urls[1]});
  assert.equal(await input.inputValue(),urls[1],'address from the previous tab must not carry to a different tab');
  assert(await page.locator('#address-suggestions').isHidden(),'popup must not carry to the next tab');
  await page.evaluate(reply=>window.showSuggestions(reply.query,reply.items,reply.request),reply);
  assert(await page.locator('#address-suggestions').isHidden());
  // Tab-completion stores its action separately from the popup; it must also die with the old tab.
  const completed=await suggest(page,input,'third');
  const row={title:'Third',detail:urls[2],label:'Address',completion:urls[2],action:{kind:'visit',url:urls[2]}};
  await page.evaluate(({query,request,row})=>window.showSuggestions(query,[row],request),{...completed,row});
  await input.press('ArrowDown');await input.press('Tab');
  assert.equal(await input.inputValue(),urls[2]);
  await update(page,{active:2,url:urls[2]});
  await input.press('Enter');
  assert.equal(await last(page,'omnibox_pick'),undefined,'completion action from previous tab must not be replayed');
  assert.deepEqual(await last(page,'navigate'),{action:'navigate',value:urls[2]});
}
async function splitAddress(page){
  await update(page,{active:1,url:urls[1],split:{panes:[1,2],focus:'second',axis:'horizontal',percent:50,urls:[urls[0],urls[1]]}});
  const second=page.locator('.split-pane[data-pane=second] input');
  const first=page.locator('.split-pane[data-pane=first] input');
  const reply=await suggest(page,second,'draft in second pane');
  await update(page,{split:{panes:[1,2],focus:'second',axis:'horizontal',percent:55,urls:[urls[0],urls[1]]}});
  assert.equal(await second.inputValue(),reply.query,'ratio changes must preserve typing in the same pane tab');
  await second.press('Control+PageDown');
  assert.equal((await last(page,'shortcut')).name,'next_tab');
  await update(page,{active:2,url:urls[2],split:{panes:[1,3],focus:'second',axis:'horizontal',percent:55,urls:[urls[0],urls[2]]}});
  assert.equal(await first.inputValue(),urls[0]);
  assert.equal(await second.inputValue(),urls[2],'pane replacement must reset address draft');
  assert(await page.locator('#address-suggestions').isHidden());
  await page.evaluate(reply=>window.showSuggestions(reply.query,reply.items,reply.request),reply);
  assert(await page.locator('#address-suggestions').isHidden());
}
async function workspaceDraft(page){
  const spaces=[{id:1,name:'Work',display:{compact_tabs:false,accent:0x112233}},
    {id:2,name:'Research',display:{}}];
  await update(page,{current_workspace:1,workspaces:spaces});
  await page.locator('#workspace-switcher').click();
  await page.locator('#workspace-name').fill('Unsaved rename');
  await page.locator('#workspace-density').selectOption('compact');
  await update(page,{workspaces:[spaces[0],{...spaces[1],name:'Renamed elsewhere'}]});
  assert.equal(await page.locator('button[data-workspace-id="2"]').textContent(),'Renamed elsewhere');
  assert.equal(await page.locator('#workspace-name').inputValue(),'Unsaved rename','an unrelated workspace update must not overwrite this editor');
  assert.equal(await page.locator('#workspace-density').inputValue(),'compact');
  await page.locator('#workspace-editor button').click();
  assert.deepEqual(await last(page,'workspace_update'),{action:'workspace_update',id:1,name:'Unsaved rename',display:{compact_tabs:true,accent:0x112233}});
  // A workspace switch must initialize the new editor using the new identity.
  await update(page,{current_workspace:2});
  assert.equal(await page.locator('#workspace-name').inputValue(),'Renamed elsewhere');
}
async function hiddenSelection(page){
  const grouped=tabs.map((tab,i)=>({...tab,...(i<2?{group:8}:{})}));
  const group={id:8,title:'Work',color:'teal',pinned:false,collapsed:false};
  await update(page,{tabs:grouped,active:2,url:urls[2],tab_groups:[group]});
  const first=page.locator('[data-tab-id="1"]'),third=page.locator('[data-tab-id="3"]');
  await first.click({modifiers:['Control']});
  await third.click({modifiers:['Control']});
  assert.equal(await page.locator('.tab.group-selected').count(),2);
  assert.equal(await first.locator('.tab-body').getAttribute('aria-description'),'Выбрана для группировки');
  assert.equal(await third.locator('.tab-body').getAttribute('aria-current'),'page');
  await page.locator('[data-tab-group-id="8"]').click();
  await update(page,{tab_groups:[{...group,collapsed:true}]});
  assert(await first.isHidden());
  assert.equal(await first.locator('.tab-body').getAttribute('aria-description'),null);
  assert.equal(await third.locator('.tab-body').getAttribute('aria-description'),'Выбрана для группировки');
  assert.equal(await page.locator('.tab.group-selected').count(),1,'collapse must not leave a hidden selected tab in a later group operation');
  await third.click({button:'right'});
  await page.locator('#group-create').click();
  await page.locator('#group-title').fill('Visible only');
  await page.locator('#group-editor button[type=submit]').click();
  assert.deepEqual(await last(page,'tab_group'),{action:'tab_group',operation:{kind:'create',ids:[3],title:'Visible only',color:'blue'}});
  await update(page,{active:0,url:urls[0]});
  assert.equal(await page.locator('[data-tab-group-id="8"]').getAttribute('aria-current'),'page');
  assert.equal(await third.locator('.tab-body').getAttribute('aria-current'),null);
}
async function splitEligibility(page){
  const fourth='https://fourth.example/';
  const choices=[{...tabs[0],split_eligible:true},{...tabs[1],title:'Settings',split_eligible:false},
    {...tabs[2],split_eligible:true},{id:4,title:'Fourth',url:fourth,split_eligible:true}];
  await update(page,{tabs:choices});
  const tab=id=>page.locator('[data-tab-id="'+id+'"]');
  const open=page.locator('#split-open');
  await tab(2).click({button:'right'});
  assert(await open.isHidden(),'service tab cannot be a new split pane');
  await page.keyboard.press('Escape');
  await tab(1).click({button:'right'});
  assert(await open.isVisible());
  await open.click();
  assert.deepEqual((await last(page,'split')).operation,{kind:'open',tab:3},'skip ineligible first alternative');
  await update(page,{active:1,url:urls[1]});
  await tab(3).click({button:'right'});
  assert(await open.isHidden(),'service tab cannot be the active split pane');
  await page.keyboard.press('Escape');
  await update(page,{active:0,url:urls[0],split:{panes:[1,3],focus:'first',axis:'horizontal',percent:50,urls:[urls[0],urls[2]]}});
  const chooser=page.locator('.split-pane[data-pane=second] select');
  assert(await chooser.locator('option[value="2"]').isDisabled());
  assert(await chooser.locator('option[value="1"]').isDisabled());
  assert(await chooser.locator('option[value="4"]').isEnabled());
  const before=await page.evaluate(()=>sent.filter(m=>m.action==='split').length);
  await chooser.evaluate(el=>{el.value='2';el.dispatchEvent(new Event('change'))});
  assert.equal(await chooser.inputValue(),'3');
  assert.equal(await page.evaluate(()=>sent.filter(m=>m.action==='split').length),before);
  await chooser.selectOption('4');
  assert.deepEqual((await last(page,'split')).operation,{kind:'choose',pane:'second',tab:4});
  // The host can decline a selection and return the same authoritative panes.
  await update(page,{});
  assert.equal(await chooser.inputValue(),'3');
  await tab(3).click({button:'right'});
  assert(await open.isHidden(),'already open peer does not offer a no-op Open beside');
  await page.keyboard.press('Escape');
  await tab(1).click({button:'right'});
  assert(await open.isVisible());
  await open.click();
  assert.deepEqual((await last(page,'split')).operation,{kind:'open',tab:4});
}
async function staleMenu(page){
  await update(page,{active:2,url:urls[2]});
  await page.locator('[data-tab-id="3"]').click({button:'right'});
  assert(await page.locator('#tab-group-menu').isVisible());
  await page.keyboard.press('Control+w');
  assert.equal((await last(page,'shortcut')).name,'close_tab');
  await update(page,{tabs:tabs.slice(0,2),active:1,url:urls[1],live_ids:[1,2]});
  assert(await page.locator('#tab-group-menu').isHidden(),'menu for removed tab must close');
  assert.equal((await last(page,'suggestion_panel')).rows,0);
}

(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  let failed=0;
  try {
    for(const [name,run] of Object.entries({ordinaryAddress,splitAddress,workspaceDraft,hiddenSelection,staleMenu,splitEligibility})){
      const page=await browser.newPage({viewport:{width:690,height:400},offline:true,reducedMotion:'reduce'});
      const errors=[];page.on('pageerror',err=>errors.push(err.message));
      try {
        await page.setContent(html);
        await page.evaluate(base=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};window.browserUpdate(base)},base);
        await run(page);
        assert.deepEqual(errors,[]);
        console.log('PASS:',name);
      } catch(error) {
        failed++;
        console.error('FAIL:',name,error.message);
      } finally {await page.close();}
    }
  } finally {await browser.close();}
  if(failed)process.exitCode=1;else console.log('PASS: tab/pane address identity, workspace drafts, hidden selection, stale group menu and eligible split targets');
})().catch(err=>{console.error(err);process.exitCode=1});
