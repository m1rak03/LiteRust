'use strict';
// Component acceptance in a real Chromium document using the existing Library CSP/styles.
// The visit callback records explicit user activations; it does not simulate native navigation.
const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const read = file => fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
const normal = (id, parent_id, title, part) =>
  ({ id, parent_id, title, url: 'https://library.test/' + (part ?? id), visited_at: 1770000000 });
const high = '18446744073709551615';
const graph = [normal('1',null,'Field notes'),normal('2','1','Rivers'),normal('3','2','Rhine','places/ch'),
  normal(high,'2','<b>Lake</b>','places/de'),normal('4','1','Поездки'),normal('5',null,'Weather')];

(async () => {
  const browser = await chromium.launch({headless:true,
    executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE || process.env.LITERUST_CHROMIUM || undefined});
  try {
    const p = await browser.newPage({viewport:{width:900,height:840}});
    const errors=[], requests=[];
    p.on('pageerror', e=>errors.push(e.message));
    p.on('request', r=>requests.push(r.url()));
    const template = read('ui/library.html').replace('<!-- ENTRIES -->','<div>Chronological list</div>');
    await p.setContent(template);
    await p.addScriptTag({content:read('ui/history-tree.js') || ' '});
    await p.addStyleTag({content:read('ui/history-tree.css') || ' '});
    assert.equal(await p.evaluate(()=>typeof window.renderHistoryTree),'function','history tree entry point');
    await p.evaluate(()=>{
      const host=document.createElement('section');host.id='fixture-tree';document.querySelector('main').append(host);
      document.querySelector('#filter').hidden=true;document.querySelector('#list').hidden=true;
      document.querySelector('h1').textContent='История';document.querySelector('main > p').textContent='Дерево посещений';
      window.visits=[];window.mount=(nodes,language)=>{window.instance=window.renderHistoryTree(host,nodes,
        {language,onVisit:(url,id)=>window.visits.push([url,id])});};
    });
    const mount=(rows,lang='en')=>p.evaluate(([rows,lang])=>window.mount(rows,lang),[rows,lang]);
    const tree=p.getByRole('tree'), search=p.getByRole('searchbox',{name:'Search the tree'});
    const ids=()=>tree.getByRole('treeitem').evaluateAll(els=>els.map(e=>e.dataset.nodeId));
    const item=id=>tree.locator('[role="treeitem"][data-node-id="'+id+'"]');
    const focusId=()=>tree.evaluate(el=>document.getElementById(el.getAttribute('aria-activedescendant'))?.dataset.nodeId);
    const visits=()=>p.evaluate(()=>window.visits);
    const output=()=>p.locator('#fixture-tree [role="status"]').innerText();
    let n=0; const pass=s=>console.log('PASS',++n,s);
    await mount(graph);
    assert.deepEqual(await ids(),['1','2','3',high,'4','5']);
    assert.equal(await item(high).getAttribute('aria-level'),'3');
    assert.equal(await item(high).getAttribute('aria-posinset'),'2');
    assert.equal(await item(high).getAttribute('aria-setsize'),'2');
    assert.equal(await item('1').getAttribute('aria-expanded'),'true');
    assert.equal(await item('5').getAttribute('aria-expanded'),null);
    assert.equal(await tree.locator('b,img,iframe,a').count(),0);
    assert.match(await item(high).innerText(),/<b>Lake<\/b>/);
    // Each rendered child must have a visible connecting geometry with its actual parent.
    for (const [parent,child] of [['1','2'],['2','3'],['2',high],['1','4']]) {
      const edge=tree.locator('svg [data-child-id="'+child+'"]');
      assert.equal(await edge.getAttribute('data-parent-id'),parent);
      const [lane,end,card]=await edge.evaluate(path=>{
        const box=path.getBoundingClientRect();
        const node=path.closest('[role=tree]').querySelector('[data-node-id="'+path.dataset.childId+'"]');
        return [box.left,box.right,node.getBoundingClientRect().left];
      });
      assert(lane<end && Math.abs(end-card)<2,'connector ends at its child card');
    }
    assert.deepEqual(await visits(),[]);
    pass('real parent-child connectors, two roots, sibling and level semantics, literal title, exact u64');
    await item('2').locator('.ht-toggle').click();
    assert.equal(await item('2').getAttribute('aria-expanded'),'false');
    assert.deepEqual(await ids(),['1','2','4','5']);
    await search.fill('PLACES/DE');
    assert.deepEqual(await ids(),['1','2',high]);
    assert.match(await output(),/1/);
    assert.deepEqual(await visits(),[]);
    await search.fill('places/'); assert.deepEqual(await ids(),['1','2','3',high]);
    await p.getByRole('button',{name:'Next match'}).click(); assert.equal(await focusId(),high);
    await p.getByRole('button',{name:'Previous match'}).click(); assert.equal(await focusId(),'3');
    await search.fill('поез'); assert.deepEqual(await ids(),['1','4']);
    await search.fill('no matching label'); assert.deepEqual(await ids(),[]);
    assert.match(await output(),/No matches/);
    await search.fill(''); assert.deepEqual(await ids(),['1','2','4','5']);
    pass('search by URL/title with ancestor context and original disclosure state restored');
    await tree.focus(); await tree.press('Home'); await tree.press('ArrowRight');
    assert.equal(await focusId(),'2');
    await tree.press('ArrowRight'); assert.equal(await focusId(),'2');
    await tree.press('ArrowDown'); await tree.press('ArrowDown'); assert.equal(await focusId(),high);
    await tree.press('ArrowLeft'); assert.equal(await focusId(),'2');
    await tree.press('End'); assert.equal(await focusId(),'5');
    assert.deepEqual(await visits(),[]);
    await tree.press('Enter'); assert.deepEqual(await visits(),[[graph[5].url,'5']]);
    await item(high).click(); assert.deepEqual(await visits(),[[graph[5].url,'5'],[graph[3].url,high]]);
    pass('keyboard traversal and disclosure never visit; real Enter/click each visit the intended URL and ID once');
    await p.setViewportSize({width:390,height:700}); await mount(graph,'ru');
    const ru=p.getByRole('searchbox',{name:'Поиск по дереву'}); assert(await ru.isVisible());
    assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
    const w=async()=> (await item('1').boundingBox()).height;
    const before=await w(); await p.getByRole('button',{name:'Увеличить'}).click(); assert((await w())>before*1.1);
    await p.getByRole('button',{name:'Сбросить масштаб'}).click(); assert(Math.abs(await w()-before)<1);
    assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
    pass('390px RU controls fit without document overflow; zoom changes card geometry; reset restores scale');
    const many=Array.from({length:1500},(_,i)=>normal(String(i+1),i===0?null:String(i),'Page '+(i+1)));
    await mount(many);
    assert((await ids()).length<65,'does not mount the full DOM for long trees');
    await tree.focus(); await tree.press('End'); assert.equal(await focusId(),'1500');
    assert.equal(await item('1500').getAttribute('aria-level'),'1500');
    const scroll=()=>tree.evaluate(el=>[el.scrollLeft,el.scrollTop]);
    const [left0,top0]=await scroll(); assert(left0>0 && top0>0);
    await tree.press('Home');
    const box=await tree.boundingBox(), x=box.x+box.width-12,y=box.y+box.height-25;
    await p.mouse.move(x,y); await p.mouse.down(); await p.mouse.move(x-100,y-120,{steps:12});await p.mouse.up();
    const [left,top]=await scroll(); assert(left>30 && top>40,'drag pans both axes');
    assert.deepEqual(await visits(),[[graph[5].url,'5'],[graph[3].url,high]]);
    await tree.press('Enter');
    assert.deepEqual(await visits(),[[graph[5].url,'5'],[graph[3].url,high]],'Enter must not open an offscreen selection after panning');
    pass('1,500-level tree is bounded in the DOM; End reveals deep branch, Home and two-axis drag pan without visiting');
    await mount([null,{},normal('1',null,'Duplicate A'),normal('1',null,'Duplicate B'),
      normal('2','1','Orphan'),normal('3','4','Cycle A'),normal('4','3','Cycle B'),normal('5','5','Self'),
      normal(9007199254740992,null,'Lossy number'),normal('18446744073709551616',null,'Too big'),
      {...normal('6',null,'Blocked'),url:'file:///private'},
      {...normal('7',null,'Blocked'),url:'https://user:pwd@library.test/private'},
      {...normal('8',null,'Blocked'),url:'javascript:void(0)'},normal(9,'4','Child after cycle')]);
    assert.deepEqual((await ids()).sort(),['2','3','4','5','9']);
    for(const id of ['2','3','4','5']) assert.equal(await item(id).getAttribute('aria-level'),'1');
    assert.equal(await item('9').getAttribute('aria-level'),'2');
    const tooMany=Array.from({length:1510},(_,i)=>normal(String(i+1),null,'Page '+(i+1)));
    await mount(tooMany); await tree.focus(); await tree.press('Home');
    assert.equal(await focusId(),'11');
    await tree.press('End'); assert.equal(await focusId(),'1510');
    // IDs represent visit allocation order, not the visible depth-first tree.
    await mount([normal('1',null,'Match A'),normal('2','1','Match B'),
      normal('3','1','Match C'),normal('4','2','Match D')]);
    await search.fill('match');
    const current=()=>tree.locator('.ht-current-match').evaluateAll(els=>els.map(e=>e.dataset.nodeId));
    assert.deepEqual(await ids(),['1','2','4','3']);
    for(const [i,id] of ['1','2','4','3'].entries()) {
      assert.equal(await focusId(),id);
      assert.deepEqual(await current(),[id]);
      assert.match(await output(),new RegExp((i+1)+'/4'));
      await p.getByRole('button',{name:'Next match'}).click();
    }
    assert.equal(await focusId(),'1');assert.deepEqual(await current(),['1']);
    await p.getByRole('button',{name:'Previous match'}).click();
    assert.equal(await focusId(),'3');assert.deepEqual(await current(),['3']);
    assert.match(await output(),/4\/4/);
    await tree.focus();await tree.press('ArrowUp');assert.equal(await focusId(),'4');
    assert.deepEqual(await current(),['4']);assert.match(await output(),/3\/4/);
    pass('next/previous follows visual branch order; active match and current/total survive focus changes');
    await mount(null,'ru'); assert.match(await output(),/Нет посещений/);
    assert.deepEqual(requests,[]); // No favicon, thumbnail or prefetch.
    assert.deepEqual(errors,[]);
    pass('invalid IDs/URLs and ambiguous duplicates omitted, cycles broken, missing parents become roots, no network/errors');
    console.log(n+' history-tree Chromium groups passed');
  } finally { await browser.close(); }
})().catch(e=>{console.error(e);process.exitCode=1;});
