const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');

const checkSplitChoices=async page=>{
  const metrics=await page.evaluate(()=>{
    const selects=[...document.querySelectorAll('.split-pane select')];
    const tabs=Array.from({length:24},(_,i)=>({id:i+1,title:'Tab '+(i+1),split_eligible:i!==22}));
    const model={...state,tabs,active:0,live_ids:[1,2],split:{panes:[1,2],focus:'first',axis:'horizontal',percent:50,
      urls:['https://first.example/','https://second.example/']}};
    function publish(){
      // Mirror distinct snapshots from the native host rather than sharing JS object references.
      browserUpdate(structuredClone(model));
      for(const [p,select] of selects.entries()){
        if(select.value!==String(model.split.panes[p])||select.length!==model.tabs.length)throw Error('wrong selected tab or row count');
        for(const [j,tab] of model.tabs.entries()){
          const o=select.options[j];
          if(o.text!==(tab.title||'Новая вкладка')||o.value!==String(tab.id)||
             o.disabled!==(tab.split_eligible===false||tab.id===model.split.panes[1-p]))throw Error('wrong choice '+p+':'+j);
        }
      }
    }
    publish();
    const log=new MutationObserver(()=>{});
    selects.forEach(s=>log.observe(s,{childList:true}));
    function count(){return log.takeRecords().reduce((n,r)=>n+[...r.addedNodes].filter(el=>el.nodeName==='OPTION').length,0)}
    const original=selects.map(s=>[...s.options]);
    selects[0].focus();
    const commandStart=sent.length;
    for(let i=0;i<96;i++){
      // Alternate a tab selected in the right pane and unrelated per-tab goal/icon metadata.
      if(i%2===0)model.split.panes[1]=model.split.panes[1]===2?3:2;
      else {model.tabs[9].goal_marked=!model.tabs[9].goal_marked;model.tabs[9].icon=model.tabs[9].goal_marked?'lock':'globe';}
      publish();
    }
    const switched=count();
    model.tabs[4].title='Переименована';model.tabs[5].split_eligible=false;model.tabs[6].title='';publish();
    const changed=count();
    const steady=selects.every((s,i)=>[...s.options].every((o,j)=>o===original[i][j]));
    const focus=document.activeElement===selects[0];
    const noChoose=!sent.slice(commandStart).some(m=>m.action==='split'&&m.operation?.kind==='choose');
    // Membership/order and returning from ordinary mode must still show the current choices.
    model.tabs.splice(8,1);model.tabs.reverse();model.tabs.push({id:100,title:'new'});publish();
    model.tabs.push({id:101,title:'last'});publish();model.tabs.pop();publish();
    browserUpdate({...structuredClone(model),split:null});
    model.tabs[0].title='Из другого набора';publish();
    log.disconnect();
    return {panels:2,tabs:24,updates:96,addedOptions:switched,addedOnTitleOrEligibilityChange:changed,steady,focus,noChoose};
  });
  console.log('split-choice-work '+JSON.stringify(metrics));
  assert.equal(metrics.addedOptions,0,'unchanged option identities should not allocate new nodes on host updates');
  assert.equal(metrics.addedOnTitleOrEligibilityChange,0);
  assert(metrics.steady&&metrics.focus&&metrics.noChoose);
};

(async () => {
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ viewport: { width: 690, height: 630 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.setContent(fs.readFileSync('ui/toolbar.html','utf8')
      .replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8')));
    await page.evaluate(() => {
      window.sent = [];
      window.ipc = { postMessage: message => sent.push(JSON.parse(message)) };
      window.browserUpdate({
        tabs: [{ id: 1, title: 'First' }, { id: 2, title: 'Second' }, { id: 3, title: 'Third' }],
        active: 0, live_ids: [1, 2], url: 'https://first.example/', window_count: 1,
      });
    });
    const latest = () => page.evaluate(() => sent.filter(message => message.action === 'split').at(-1)?.operation);
    await page.locator('[data-tab-id="2"]').click({button:'right'});
    await page.locator('#split-open').click();
    assert.deepEqual(await latest(), {kind:'open',tab:2});
    await page.evaluate(() => window.browserUpdate({
      ...state, split:{panes:[1,2],focus:'first',axis:'horizontal',percent:50,
        urls:['https://first.example/','https://second.example/']}
    }));
    assert(!(await page.locator('#address').isVisible()));
    assert.equal(await page.locator('.split-pane[data-active=true]').getAttribute('data-pane'),'first');
    const pane = name => page.locator('.split-pane[data-pane="'+name+'"]');
    const second = pane('second').locator('input');
    assert.equal(await second.inputValue(), 'https://second.example/');
    await second.fill('https://new.example/');
    await second.press('Enter');
    assert.deepEqual(await latest(),{kind:'navigate',pane:'second',value:'https://new.example/'});
    assert.equal(await pane('first').locator('input').inputValue(), 'https://first.example/');
    await pane('first').locator('select').selectOption('3');
    assert.deepEqual(await latest(),{kind:'choose',pane:'first',tab:3});
    await page.locator('#split-axis').selectOption('vertical');
    assert.deepEqual(await latest(),{kind:'axis',axis:'vertical'});
    await page.locator('#split-ratio').evaluate(element => {
      element.value = 33;element.dispatchEvent(new Event('change'));
    });
    assert.deepEqual(await latest(),{kind:'resize',percent:33});
    await page.locator('#split-swap').click();
    assert.deepEqual(await latest(),{kind:'swap'});
    await pane('second').locator('button').click();
    assert.deepEqual(await latest(),{kind:'close',pane:'second'});
    await page.locator('#split-exit').click();
    assert.deepEqual(await latest(),{kind:'exit'});
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    if(process.env.LITERUST_SPLIT_TEST_SCREENSHOT) await page.screenshot({path:process.env.LITERUST_SPLIT_TEST_SCREENSHOT});
    await page.evaluate(() => window.browserUpdate({ ...state, split:null }));
    assert(await page.locator('#address').isVisible());
    await checkSplitChoices(page);
    assert.deepEqual(errors, []);
    console.log('PASS: split context action, separate addresses, tab chooser, resize, swap and ordinary mode');
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
