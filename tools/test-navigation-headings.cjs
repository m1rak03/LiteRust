'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const {chromium} = require('playwright');

(async () => {
  const browser = await chromium.launch({headless:true,...(process.env.LITERUST_TEST_BROWSER_EXECUTABLE ? {executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE} : {})});
  try {
    const page = await browser.newPage({viewport:{width:800,height:500}});
    const source = fs.readFileSync('ui/navigation-headings.js','utf8');
    let requests = 0;
    page.on('request', () => requests++);
    const fixture = '<style>body{margin:0}h2{margin:0;height:55px}section{height:700px}</style>' +
      '<section><h2>Раздел <b>один</b></h2><input type=password value="never-export">' +
      '<div hidden><h2>hidden</h2></div><form><h2>form heading</h2></form>' +
      '<div contenteditable><h2>draft</h2></div><div inert><h2>inert</h2></div>' +
      '<div aria-hidden=true><h2>aria hidden</h2></div><div style="opacity:0"><h2>transparent</h2></div></section>' +
      '<h2 id=last>Second</h2><section></section>';
    const fixturePage = async html => {
      await page.setContent(html);
      return await page.evaluateHandle(source);
    };
    let api=await fixturePage(fixture);
    const take=(id,which=api)=>which.evaluate((a,id)=>a.capture(id),id);
    const go=(id,index,which=api)=>which.evaluate((a,[id,index])=>a.scroll(id,index),[id,index]);
    let snapshot=await take('1');
    assert.deepEqual(snapshot,{labels:['Раздел один','Second'],current:0});
    assert.equal(await page.evaluate(()=>window.scrollY),0);
    assert.equal(await go('x',1),false);
    assert.equal(await go('1',1),true);
    assert(await page.evaluate(()=>window.scrollY>=690));
    assert.equal(await go('1',0),false); // Consume once only.
    snapshot=await take('2');
    assert.equal(snapshot.current,1);
    assert.equal(await take('1'),null);
    await page.evaluate(()=>document.querySelector('#last').replaceWith(document.querySelector('#last').cloneNode(true)));
    assert.equal(await go('2',1),false); // Same string, different node.
    api=await fixturePage(fixture);
    await take('3');
    await page.evaluate(()=>document.body.appendChild(document.createElement('h2')).textContent='Second');
    assert.equal(await go('3',1),false); // Mutation: potential new duplicate elsewhere.
    api=await fixturePage(fixture);
    await take('1');
    await page.evaluate(()=>document.body.appendChild(document.createElement('iframe')));
    assert.equal(await go('1',1),false,'a new child frame invalidates the pending target');
    api=await fixturePage('<h2>A<input type=password value="SECRET"></h2>');
    assert.equal(await take('1'),null); // Do not read an embedded control.
    api=await fixturePage('<h2><span style="opacity:0">SECRET</span>A</h2>');
    assert.equal(await take('1'),null); // Do not flatten partially hidden headings.
    api=await fixturePage('<h2 style="color:rgba(200,10,1,0)">SECRET</h2>');
    assert.equal(await take('1'),null); // Non-black transparent text is still private.
    api=await fixturePage('<h2>X</h2><div style="height:10000px"></div><div style="content-visibility:auto"><h2>X</h2></div>');
    assert.equal(await take('1'),null); // A skipped offscreen subtree may hold a duplicate.
    api=await fixturePage('<div style="display:flex"><h2>A</h2><h2>B</h2></div>');
    assert.equal((await take('1')).current,null); // Two headings on the same source line.
    api=await fixturePage('<h2>'+('x'.repeat(193))+'</h2>');
    assert.equal(await take('1'),null);
    api=await fixturePage('<h2>X</h2>'.repeat(129));
    assert.equal(await take('1'),null); // A truncated list cannot prove uniqueness.
    api=await fixturePage('<p>Before first heading</p><div style="height:900px"></div><h2>X</h2>');
    assert.equal((await take('1')).current,null); // No percentage fallback.
    api=await fixturePage(fixture);
    await take('1');
    const nextApi=await page.evaluateHandle(source);
    assert.equal(await go('1',1,nextApi),false); // New adapter has no retained snapshot.
    // A retained adapter belongs to one document URL, including same-document
    // hash/SPA moves between native identity checks and JS execution.
    await page.evaluate(()=>history.replaceState(null,'','#new-view'));
    assert.equal(await take('2',nextApi),null,'old URL must not capture the new view');
    assert.equal(await go('1',1),false,'old URL must not scroll the new view');
    assert.equal(requests,0);
    console.log('PASS: synthetic Chromium heading capture; explicit one-use scroll; stale DOM, limits, private-content exclusions; no requests.');
  } finally { await browser.close(); }
})().catch(e=>{console.error(e);process.exitCode=1;});
