'use strict';
const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const payload=(lang,kind='normal',token='18446744073709551615',mode='list')=>JSON.parse(execFileSync(process.env.CARGO||'cargo',
  ['run','--quiet','--locked','--no-default-features','--example','history_tree_fixture','--',lang,kind,token,mode],
  {encoding:'utf8',maxBuffer:96*1024*1024}));
const limit=256*1024;
function bounded(data) {
  assert(Buffer.byteLength(data.shell,'utf8')<1024*1024);
  assert(Buffer.byteLength(data.shell,'utf16le')<1024*1024);
  assert(!data.shell.includes('https://fixture.example/'));
  for(const s of data.batches) {
    assert(Buffer.byteLength(s,'utf8')<=limit);
    assert(Buffer.byteLength(s,'utf16le')<=limit);
  }
}
const apply=async(p,data)=>{for(const s of data.batches) await p.evaluate(s);};
(async () => {
  const browser = await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||process.env.LITERUST_CHROMIUM||undefined});
  try {
    for (const [lang, width] of [['en',900],['ru',390],['en',320]]) {
      const p=await browser.newPage({viewport:{width,height:800}});
      const errors=[],requests=[];p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>requests.push(r.url()));
      const data=payload(lang);bounded(data);
      await p.setContent(data.shell);
      const list=p.locator('#history-list-mode'),tree=p.locator('#history-tree-mode');
      assert(await p.locator('#history-load-status').isVisible());
      assert(await tree.isDisabled());assert(await p.locator('#filter').isDisabled());
      assert.equal(await p.locator('.entry').count(),0);
      await apply(p,data);
      assert(await p.locator('#history-load-status').isHidden());assert(await tree.isEnabled());
      assert(await list.isVisible());assert(await p.locator('#list').isVisible());
      assert(await p.locator('#history-tree-panel').isHidden());
      await p.locator('#filter').fill('old');
      assert.equal(await p.locator('.entry:visible').count(),1);
      assert.equal(await p.locator('.entry:visible').getAttribute('href'),'https://fixture.example/old');
      await tree.click(); assert(await p.locator('#list').isHidden());
      assert.equal(await tree.getAttribute('aria-pressed'),'true');
      const graph=p.getByRole('tree');assert(await graph.isVisible());
      assert.equal(await graph.locator('[data-child-id="2"]').getAttribute('data-parent-id'),'1');
      assert.equal(await graph.locator('[data-child-id="3"]').getAttribute('data-parent-id'),'1');
      assert.equal(await graph.locator('i').count(),0);
      await list.click();assert(await graph.isHidden());assert.equal(await p.locator('#filter').inputValue(),'old');
      assert.equal(await p.locator('.entry:visible').count(),1);
      await tree.click(); assert(await graph.isVisible());
      assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
      assert.deepEqual(errors,[]);
      assert.deepEqual(requests,['tree','list','tree'].map(mode=>'literust://history-mode/18446744073709551615/'+mode));
      console.log('PASS history modes',lang,width); await p.close();
    }
    // Independently exercise the receiver: a raw string may fit but its
    // canonical href can exceed the actual navigation limit.
    {
      const p=await browser.newPage();
      const token='98';
      await p.setContent(payload('en','normal',token).shell);
      const over='https://fixture.test/'+'あ'.repeat(1000);
      const valid='https://fixture.test/あ';
      assert(over.length<8192 && new URL(over).href.length>8192);
      await p.evaluate(({token,over,valid})=>window.historyPageAppend(token,0,[
        ['l',over,'Cannot reopen'], ['l',valid,'Can reopen']
      ],true),{token,over,valid});
      assert.equal(await p.locator('.entry').count(),1);
      assert.equal(await p.locator('.entry strong').textContent(),'Can reopen');
      await p.close();
      console.log('PASS receiver rejects URLs whose normalized href cannot be reopened');
    }
    // Opening a *new document* must restore only the chosen view, not a search.
    {
      const p = await browser.newPage();
      const cdp=await p.context().newCDPSession(p);
      await cdp.send('Page.enable');
      const attempts=[];
      cdp.on('Page.frameRequestedNavigation',e=>attempts.push(e.url));
      let mode='list';
      for (const [token,next] of [['71','tree'],['72','list'],['73','tree']]) {
        const data=payload('en','normal',token,mode);
        await p.goto('about:blank');await p.setContent(data.shell);
        assert(await p.locator('#history-tree-mode').isDisabled());
        await apply(p,data);
        assert.equal(await p.locator('#history-'+mode+'-mode').getAttribute('aria-pressed'),'true','fresh shell restores '+mode);
        assert.equal(await p.locator('#filter').inputValue(),'');
        assert.equal(await p.locator('.entry').count(),2);
        if(mode==='list')await p.locator('#filter').fill('not persisted');
        // Script-only UI changes and hydration must not emit writes. Only a
        // trusted click produces the exact token/enum, with no search data.
        const n=attempts.length;
        await p.locator('#history-'+mode+'-mode').evaluate(b=>b.click());
        const route=new Promise((resolve,reject)=>{
          const timer=setTimeout(()=>{cdp.off('Page.frameRequestedNavigation',done); reject(Error('missing trusted mode navigation'));},3000);
          function done(e){clearTimeout(timer);resolve(e.url);}
          cdp.once('Page.frameRequestedNavigation',done);
        });
        const [url]=await Promise.all([route,p.locator('#history-'+next+'-mode').click()]);
        assert.equal(url,'literust://history-mode/'+token+'/'+next);
        assert.deepEqual(attempts.slice(n),[url]);
        mode=url.split('/').pop(); // Native storage is independently exercised in Rust.
      }
      console.log('PASS fresh shells restore List -> Tree -> List; trusted click only, no query carried');
      await p.close();
    }
    const p=await browser.newPage({viewport:{width:690,height:750}});
    const errors=[],requests=[];p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>requests.push(r.url()));
    const large=payload('en','large','82');bounded(large);
    assert(large.batches.length>40);
    console.log('bounded shell UTF16 bytes:',Buffer.byteLength(large.shell,'utf16le'),'batches:',large.batches.length,
      'max UTF16 bytes:',Math.max(...large.batches.map(s=>Buffer.byteLength(s,'utf16le'))));
    await p.setContent(large.shell);
    // The same receiver in a different document must reject a stale snapshot.
    const old=payload('en','normal','81');await apply(p,old);
    assert.equal(await p.locator('.entry').count(),0);
    assert(await p.locator('#history-tree-mode').isDisabled());
    await apply(p,large);
    assert.equal(await p.locator('.entry').count(),1500);
    assert.equal(await p.locator('.entry').first().locator('strong').textContent(),'Page 1499 <b>literal</b>');
    assert.equal(await p.locator('.entry').last().locator('strong').textContent(),'Page 0 <b>literal</b>');
    assert.equal(await p.locator('.entry b').count(),0);
    await p.locator('#filter').fill('tail=exact-search');assert.equal(await p.locator('.entry:visible').count(),720);
    await p.locator('#filter').fill('visit-0?');assert.equal(await p.locator('.entry:visible').count(),1);
    assert.equal((await p.locator('.entry:visible').getAttribute('href')).length,8192);
    // Repeated or late failure calls cannot modify a complete snapshot.
    await apply(p,large);await p.evaluate(large.failure);assert.equal(await p.locator('.entry').count(),1500);
    assert(await p.locator('#history-load-status').isHidden());
    console.log('PASS 1,500 ordinary visits including 720 max-length URLs: searchable, complete, no stale batches');
    await p.goto('about:blank');await p.setContent(large.shell);
    await p.evaluate(large.batches[1]);assert.match(await p.locator('#history-load-status').textContent(),/Could not load/);
    await apply(p,large);assert.equal(await p.locator('.entry').count(),0);
    assert(await p.locator('#history-tree-mode').isDisabled());
    await p.goto('about:blank');await p.setContent(large.shell);
    await p.evaluate(large.batches[0]);await p.evaluate(large.failure);
    assert.match(await p.locator('#history-load-status').textContent(),/Could not load/);
    assert(await p.locator('#filter').isEnabled());assert(await p.locator('#history-tree-mode').isDisabled());
    assert(await p.locator('.entry').count()>0);assert(await p.locator('.entry').count()<1500);
    const legacy=payload('en','legacy','83');await p.goto('about:blank');await p.setContent(legacy.shell);await apply(p,legacy);
    assert.equal(await p.locator('.entry').count(),2);
    await p.locator('#history-tree-mode').click();
    assert.match(await p.locator('#history-tree-mount [role=status]').textContent(),/No visits/);
    await p.locator('#history-list-mode').click();
    await p.locator('#filter').fill('old');assert.equal(await p.locator('.entry:visible').count(),1);
    const empty=payload('ru','empty','84');await p.goto('about:blank');await p.setContent(empty.shell);await apply(p,empty);
    assert(await p.locator('#history-list-empty').isVisible());
    await p.locator('#filter').fill('missing');assert(await p.locator('#filter-empty').isHidden());
    await p.locator('#history-tree-mode').click();assert(await p.locator('#history-list-empty').isHidden());
    assert.match(await p.locator('#history-tree-mount [role=status]').textContent(),/Нет посещений/);
    assert.deepEqual(errors,[]);
    assert.deepEqual(requests,['83/tree','83/list','84/tree'].map(s=>'literust://history-mode/'+s));
    console.log('PASS rejected wrong token/order, explicit incomplete transfer, legacy-only and empty states');
    await p.close();
  } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
