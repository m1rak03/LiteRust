'use strict';
// Portable oracle/fixture checks only. Chromium does NOT run LiteRust's
// native WebView2 menu; do not report this as native acceptance.
const assert = require('node:assert/strict');
const {randomBytes} = require('node:crypto');
const {serve,checkLoads,checkProfile} = require('./link-origin-operator-fixture.cjs');
const {chromium} = require('playwright');
const http = require('node:http');

async function main() {
  const nonce=randomBytes(16).toString('hex'), host=await serve(nonce);
  let browser;
  try {
    browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
    const ctx=await browser.newContext({serviceWorkers:'block'});
    const blocked=[];
    await ctx.route('**/*',route=>{
      if(route.request().url().startsWith(host.base)) return route.continue();
      blocked.push(route.request().resourceType()); return route.abort();
    });
    const p=await ctx.newPage();
    await p.goto(host.base+'source'); assert.equal(await p.title(),'L22 Start');
    await p.locator('#dismiss').click({button:'right'}); await p.keyboard.press('Escape');
    assert.equal(ctx.pages().length,1);
    // A fabricated DOM event must not arm the stale-document transition.
    await p.locator('#stale').dispatchEvent('contextmenu');
    await new Promise(resolve=>setTimeout(resolve,2000)); assert.equal(p.url(),host.base+'source');
    // This genuine Chromium input only drives the page's voluntary navigation.
    await p.locator('#stale').click({button:'right'}); await p.waitForURL(host.base+'replacement');
    assert.ok(await p.frameLocator('iframe').getByRole('link',{name:'Framed link'}).isVisible());
    assert.equal(await p.locator('#editable').evaluate(el=>el.isContentEditable),true);
    const [popup]=await Promise.all([p.waitForEvent('popup'),p.getByRole('link',{name:'Ordinary popup'}).click()]);
    await popup.waitForLoadState(); assert.equal(popup.url(),host.base+'popup');
    checkLoads(host,['source','replacement','popup']); assert.deepEqual(blocked,[]);

    // An extra request used to disappear when the server refused it. Keep
    // this at the end of the real positive sequence so only the refusal, not
    // missing documents, can reject the attended checkpoint.
    const partial=['source','replacement','popup'];
    const before=[...host.hits];
    const wrong=await new Promise((resolve,reject)=>{
      http.get(host.base+'a',{headers:{Host:'foreign.invalid'}},r=>{r.resume(); resolve(r.statusCode)}).on('error',reject);
    });
    assert.equal(wrong,404); assert.deepEqual(host.hits,before);
    assert.throws(()=>checkLoads(host,partial),/Fixture rejected an unexpected request/);
    assert.equal((await fetch(host.base+'a',{method:'POST'})).status,404);
    assert.equal((await fetch(host.base+'../wrong/a')).status,404); assert.deepEqual(host.hits,before);
    // Refusal is sticky. A later permitted load cannot erase it.
    assert.equal((await fetch(host.base+'a')).status,200);
    assert.throws(()=>checkLoads(host,[...partial,'a']),/Fixture rejected an unexpected request/);
    const expected=['source','change.js','replacement','frame','popup','a','b']; checkLoads({hits:expected,rejected:false});
    assert.throws(()=>checkLoads({hits:expected}),/Fixture rejected an unexpected request/);
    for(const invalid of [[...expected,'stale-child'],[...expected,'a'],expected.filter(h=>h!=='frame'),expected.filter(h=>h!=='change.js'),[...expected.slice(0,-2),'b','a']])
      assert.throws(()=>checkLoads({hits:invalid,rejected:false}));
    const tabs=['literust://newtab',...['replacement','popup','a','b'].map(x=>host.base+x)].map(url=>({url}));
    const clean={tabs,groups:[]}; checkProfile(clean,host.base,null);
    const grouped={tabs:[...tabs.slice(3).map(t=>({...t,group:7})),...tabs.slice(0,3)],groups:[{id:7,title:'L22-sample',color:'blue'}]};
    checkProfile(grouped,host.base,'L22-sample');
    assert.throws(()=>checkProfile(grouped,host.base,null));
    for(const invalid of [
      {...grouped,tabs:grouped.tabs.map((t,i)=>i===4?{...t,group:7}:t)},
      {...grouped,tabs:grouped.tabs.map((t,i)=>i===0?{...t,group:null}:t)},
      {...grouped,groups:[...grouped.groups,...grouped.groups]},
      {...grouped,tabs:[grouped.tabs[1],grouped.tabs[0],...grouped.tabs.slice(2)]}])
      assert.throws(()=>checkProfile(invalid,host.base,'L22-sample'));
    console.log('PASS: Chromium '+browser.version()+' loopback fixture (dismiss, real DOM contextmenu followed by document replacement, subframe/editable targets, ordinary popup) and negative HTTP/profile oracles; no native item selected or group created here.');
  } finally {try{if(browser)await browser.close();}finally{await host.close();}}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
