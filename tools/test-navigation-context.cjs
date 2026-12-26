const { chromium }=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const { execFileSync }=require('node:child_process');
const fixture=require('./rust-fixture.cjs');
const toolbar=fs.readFileSync('ui/toolbar.html','utf8')
  .replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
const base={tabs:[{id:1,title:'First'},{id:2,title:'Second'}],active:0,
  live_ids:[1,2],url:'https://first.example/',current_workspace:12,
  window_count:1,online_suggestions:true,search_engine:'bing'};
function homeFixture(){
  return process.env.LITERUST_NEW_TAB_FIXTURE_EXE
    ?execFileSync(process.env.LITERUST_NEW_TAB_FIXTURE_EXE,[],{encoding:'utf8'})
    :fixture('newtab-preview');
}
const toolbarFixture=language=>process.env.LITERUST_CONTROLS_FIXTURE_EXE?execFileSync(process.env.LITERUST_CONTROLS_FIXTURE_EXE,[language],{encoding:'utf8'}):fixture('security_controls',language);
async function update(page,patch){await page.evaluate(patch=>window.browserUpdate({...state,...patch}),patch);}
const latest=(page,action)=>page.evaluate(action=>sent.filter(m=>m.action===action).at(-1),action);
const count=(page,action)=>page.evaluate(action=>sent.filter(m=>m.action===action).length,action);
async function request(page,input,query,action='suggest'){
  const previous=(await latest(page,action))?.request;
  await input.fill(query);
  await page.waitForFunction(({action,query,previous})=>sent.some(m=>m.action===action&&m.query===query&&m.request!==previous),{action,query,previous});
  return latest(page,action);
}
async function suggestReply(page,request,row){
  await page.evaluate(({request,row})=>window.showSuggestions(request.query,[row],request.request),{request,row});
}
const row={title:'Synthetic search',detail:'Bing',label:'Search',completion:'synthetic.example',action:{kind:'search',query:'synthetic.example'}};
async function privateBadge(page){
  const badge=page.locator('#mode-badge');
  assert(await badge.isHidden());
  for(const [width,height] of [[690,400],[1120,780]]){
    await page.setViewportSize({width,height});
    await update(page,{private_mode:true,online_suggestions:true});
    assert(await badge.isVisible(),'private mode must remain visibly identified');
    assert.equal(await badge.textContent(),'ПРИВАТНО');
    assert(await page.locator('#online-suggestions').isDisabled());
    const geometry=await page.locator('.controls').evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth}));
    assert(geometry.scroll<=geometry.width+1,'private badge clipped the toolbar at '+width);
    await update(page,{private_mode:false});
    assert(await badge.isHidden(),'ordinary window must not look private');
  }
}
async function toolbarCancel(page){
  const input=page.locator('#address');
  const a=await request(page,input,'cancel first synthetic');
  const b=await request(page,input,'cancel second synthetic');
  assert.deepEqual(await latest(page,'cancel_suggest'),{action:'cancel_suggest',request:a.request,workspace:12});
  await input.press('Escape');
  assert.deepEqual(await latest(page,'cancel_suggest'),{action:'cancel_suggest',request:b.request,workspace:12});
  assert.equal(await count(page,'cancel_suggest'),2,'blur after Escape must not double-cancel');
  const before=await count(page,'suggest');
  await input.evaluate(el=>{el.focus();el.value='not sent';el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}));});
  await page.waitForTimeout(300);
  assert.equal(await count(page,'suggest'),before,'debounced, unsent query must not reach host');
  assert.equal(await count(page,'cancel_suggest'),2,'unsent request must not be cancelled with a guessed ID');

  const c=await request(page,input,'cancel on blur synthetic');
  await suggestReply(page,c,row);
  await page.locator('#profile-account').focus();
  assert.deepEqual(await latest(page,'cancel_suggest'),{action:'cancel_suggest',request:c.request,workspace:12});
  assert(await page.locator('#address-suggestions').isHidden());
  const d=await request(page,input,'cancel on chosen synthetic');
  await suggestReply(page,d,row);
  await input.press('ArrowDown');await input.press('Enter');
  assert.deepEqual(await latest(page,'cancel_suggest'),{action:'cancel_suggest',request:d.request,workspace:12});
  assert.deepEqual(await latest(page,'omnibox_pick'),{action:'omnibox_pick',target:row.action,workspace:12,pane:null});
  const old=await request(page,input,'cancel old workspace synthetic');
  await update(page,{current_workspace:13});
  assert.deepEqual(await latest(page,'cancel_suggest'),{action:'cancel_suggest',request:old.request,workspace:12},'cancel token retains the original workspace');
}
async function homeCancel(page){
  const input=page.locator('#q');
  const a=await request(page,input,'cancel home first','home_suggest');
  const b=await request(page,input,'cancel home second','home_suggest');
  assert.deepEqual(await latest(page,'cancel_home_suggest'),{action:'cancel_home_suggest',request:a.request});
  await input.press('Escape');
  assert.deepEqual(await latest(page,'cancel_home_suggest'),{action:'cancel_home_suggest',request:b.request});
  const c=await request(page,input,'cancel home blur','home_suggest');
  await suggestReply(page,c,row);
  await page.locator('#home-edit-toggle').focus();
  assert.deepEqual(await latest(page,'cancel_home_suggest'),{action:'cancel_home_suggest',request:c.request});
  assert(await page.locator('#home-suggestions').isHidden());
  const before=await count(page,'home_suggest'),cancelled=await count(page,'cancel_home_suggest');
  await input.evaluate(el=>{el.focus();el.value='not sent';el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}));});
  await page.waitForTimeout(300);
  assert.equal(await count(page,'home_suggest'),before);
  assert.equal(await count(page,'cancel_home_suggest'),cancelled);
}
async function homeCompletion(page){
  const input=page.locator('#q');
  async function complete(text){
    const req=await request(page,input,text,'home_suggest');
    await suggestReply(page,req,row);
    await input.press('ArrowDown');await input.press('Tab');
    assert.equal(await input.inputValue(),row.completion);
  }
  await complete('escape old completion');
  await input.press('Escape');
  await input.press('Enter');
  assert.equal(await count(page,'home_search'),0,'Escape must discard completed action');
  assert.deepEqual(await latest(page,'navigate'),{action:'navigate',value:row.completion});
  await complete('blur old completion');
  await page.locator('#home-edit-toggle').focus();
  await input.focus();await input.press('Enter');
  assert.equal(await count(page,'home_search'),0,'blur away and back must not revive old action');
  await complete('accepted completion');
  await page.locator('#search .search-submit').click();
  assert.deepEqual(await latest(page,'home_search'),{action:'home_search',query:row.action.query},'intentional submit-button click should retain the accepted completion');
  await input.focus();await input.press('Enter');
  assert.equal(await count(page,'home_search'),1,'accepted completion is consumed once');
  await complete('accepted keyboard submit');
  await input.press('Tab');
  const submit=page.locator('#search .search-submit');
  assert(await submit.evaluate(el=>el===document.activeElement));
  await submit.press('Space');
  assert.equal(await count(page,'home_search'),2,'keyboard submit consumes accepted completion');
}
async function compositionStart(page,home=false){
  const input=page.locator(home?'#q':'#address');
  const action=home?'home_suggest':'suggest';
  const before=await count(page,action);
  await input.evaluate(el=>{
    el.focus();el.value='before composition';
    el.dispatchEvent(new Event('input',{bubbles:true}));
    el.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true,data:''}));
  });
  await page.waitForTimeout(300);
  assert.equal(await count(page,action),before,'compositionstart must stop pending pre-composition query');
  await input.evaluate(el=>{el.value='после ввода';el.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true,data:'после ввода'}))});
  await page.waitForFunction(action=>sent.some(m=>m.action===action&&m.query==='после ввода'),action);
}
async function onlineBoundary(page){
  const input=page.locator('#address');
  const first=await request(page,input,'online prefix synthetic');
  await suggestReply(page,first,row);
  assert(await page.locator('#address-suggestions').isVisible());
  await update(page,{online_suggestions:false});
  assert.deepEqual(await latest(page,'cancel_suggest'),{action:'cancel_suggest',request:first.request,workspace:12});
  assert(await page.locator('#address-suggestions').isHidden());
  const next=await request(page,input,'local prefix synthetic');
  await page.evaluate(({next,row})=>window.showSuggestions(next.query,[row],next.request,true),{next,row});
  assert(await page.locator('#address-suggestions').isHidden(),'online response must not reappear after opt-out');
  await suggestReply(page,next,row);
  assert(await page.locator('#address-suggestions').isVisible(),'local suggestions remain available');
}
async function cleanEditorSync(page){
  const toggle=page.locator('#home-edit-toggle'),title=page.locator('#home-title');
  await toggle.click();
  const peer=await page.evaluate(()=>({...window.homeState,title_text:'Saved in the other tab'}));
  await title.focus(); // Focusing alone does not create a draft.
  await page.evaluate(peer=>window.homeSync(peer,true),peer);
  assert.equal(await title.inputValue(),peer.title_text,'an untouched editor must follow the confirmed dashboard');
  assert(await page.locator('#home-discard').isDisabled());
  await page.locator('#home-edit-close').click();
  assert.equal((await latest(page,'save_home'))?.value.title_text,peer.title_text,'Done must not revert another tab');
  await toggle.click();
  await title.fill('Typing, not blurred yet');
  await page.evaluate(peer=>window.homeSync({...peer,title_text:'Saved again'},true),peer);
  assert.equal(await title.inputValue(),'Typing, not blurred yet','do not overwrite a pending edit before change/blur');
  await page.locator('#home-discard').click();
  assert.equal(await page.locator('#greeting').textContent(),'Saved again');
}
async function pendingDiscard(page){
  await page.locator('#home-edit-toggle').click();
  const title=page.locator('#home-title'),discard=page.locator('#home-discard');
  await title.fill('Never sent');
  assert(await discard.isEnabled(),'first text edit must enable Discard without a detour through another control');
  await discard.click();
  assert(await page.locator('#home-editor').isHidden());
  assert.equal(await count(page,'save_home'),0);
}
async function groupTitleValidation(page){
  const tab=id=>page.locator('[data-tab-id="'+id+'"]');
  await tab(1).click({modifiers:['Control']});await tab(2).click({modifiers:['Control']});
  await tab(2).click({button:'right'});await page.locator('#group-create').click();
  const title=page.locator('#group-title');
  for(const invalid of ['   ','Work\u0007group']){
    await title.fill(invalid);await title.press('Enter');
    assert.equal(await count(page,'tab_group'),0,'an invalid title must not drop the selected tabs or send a doomed operation');
    assert(await title.isVisible());
    assert(await title.evaluate(el=>el===document.activeElement&&!el.validity.valid));
  }
  await title.fill('My group');await title.press('Enter');
  assert.deepEqual((await latest(page,'tab_group')).operation,{kind:'create',ids:[1,2],title:'My group',color:'blue'});
}
async function bookmarkActionName(page){
  const button=page.locator('#bookmark');
  for(const marked of [true,false]){
    await update(page,{bookmarked:marked});
    const en=await page.locator('html').getAttribute('lang')==='en';
    const expected=marked?(en?'Remove bookmark':'Удалить из закладок'):(en?'Add bookmark':'Добавить в закладки');
    assert.equal(await button.getAttribute('title'),expected);
    assert.equal(await page.getByRole('button',{name:expected,exact:true}).and(button).count(),1,'spoken bookmark action must agree with its current action');
  }
}
async function warningParity(page){
  const firstUrl='http://example.test/',secondUrl='https://xn--e1afmkfd.example/';
  const en=await page.evaluate(()=>document.documentElement.lang==='en');
  const warnings=en?['Unencrypted HTTP connection. Avoid entering passwords or payment details.','Internationalized domain shown in Punycode (xn--). Check the address before entering a password. This does not mean the site is malicious.']:
    ['Незащищённое соединение HTTP. Не вводите пароли и платёжные данные.','Домен в Punycode (xn--): проверьте адрес перед вводом пароля. Это не означает, что сайт вредоносный.'];
  await update(page,{url:firstUrl,url_warning:warnings[0]});
  const ordinary=page.locator('#secure');
  assert.equal(await ordinary.getAttribute('title'),warnings[0]);
  assert.equal(await ordinary.getAttribute('data-icon'),'warning');
  await update(page,{split:{panes:[1,2],focus:'first',axis:'horizontal',percent:50,
    urls:[firstUrl,secondUrl],warnings}});
  const indicators=page.locator('.split-pane .split-security');
  assert.equal(await indicators.count(),2,'each visible address needs independent status');
  assert.equal(await ordinary.getAttribute('aria-label'),warnings[0],'ordinary warning requires accessible name');
  for(let i=0;i<2;i++){
    assert(await indicators.nth(i).isVisible());
    assert.equal(await indicators.nth(i).getAttribute('data-icon'),'warning');
    assert.equal(await indicators.nth(i).getAttribute('aria-label'),warnings[i]);
  }
  const split={panes:[2,1],focus:'second',axis:'horizontal',percent:50,
    urls:[secondUrl,'https://plain.example/'],warnings:[warnings[1],null]};
  await update(page,{url:'https://plain.example/',url_warning:null,split});
  assert.equal(await indicators.nth(0).getAttribute('aria-label'),warnings[1]);
  assert.equal(await indicators.nth(1).getAttribute('data-icon'),'lock');
  await update(page,{split:null});
  assert(await ordinary.isVisible());
  assert.equal(await ordinary.getAttribute('data-icon'),'lock');
  const encrypted=en?'HTTPS (encrypted connection, not a guarantee of site safety)':'HTTPS (зашифрованное соединение, не гарантия безопасности сайта)';
  assert.equal(await ordinary.getAttribute('aria-label'),encrypted);
  assert.equal(await ordinary.getAttribute('title'),encrypted);
  assert.equal(await indicators.nth(1).getAttribute('aria-label'),encrypted);
}
(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  let failed=0;
  try {
    const home=homeFixture(),english=toolbarFixture('en'),russian=toolbarFixture('ru');
    for(const [name,isHome,run] of [
      ['privateBadge',false,privateBadge],['toolbarCancel',false,toolbarCancel],
      ['homeCancel',true,homeCancel],['homeCompletion',true,homeCompletion],
      ['toolbarComposition',false,page=>compositionStart(page,false)],
      ['homeComposition',true,page=>compositionStart(page,true)],['onlineBoundary',false,onlineBoundary],
      ['cleanEditorSync',true,cleanEditorSync],['pendingDiscard',true,pendingDiscard],
      ['groupTitleValidationRU','ru',groupTitleValidation],['groupTitleValidationEN','en',groupTitleValidation],
      ['bookmarkActionNameRU','ru',bookmarkActionName],['bookmarkActionNameEN','en',bookmarkActionName],
      ['warningParityRU',false,warningParity],['warningParityEN','en',warningParity],
    ]){
      const page=await browser.newPage({viewport:{width:690,height:400},offline:true,reducedMotion:'reduce'});
      const errors=[];page.on('pageerror',err=>errors.push(err.message));
      try {
        await page.setContent(isHome===true?home:isHome==='en'?english:isHome==='ru'?russian:toolbar);
        if(isHome===true)await page.evaluate(()=>{window.sent=[];window.homeSend=x=>{sent.push(JSON.parse(JSON.stringify(x)));return true;}});
        else await page.evaluate(base=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};window.browserUpdate(base)},base);
        await run(page);
        assert.deepEqual(errors,[]);
        console.log('PASS:',name);
      } catch(error){failed++;console.error('FAIL:',name,error.message);}
      finally{await page.close();}
    }
  }finally{await browser.close();}
  if(failed)process.exitCode=1;else console.log('PASS: navigation/keyboard contexts, home drafts, tab group validation and toolbar accessibility');
})().catch(err=>{console.error(err);process.exitCode=1});
