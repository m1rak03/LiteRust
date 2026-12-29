'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs');
const {chromium}=require('playwright');
(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  try{
    for(const lang of ['ru','en']) for (const width of [320,390,900]) {
      const page=await browser.newPage({viewport:{width,height:600}});
      await page.setContent(fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8')));
      await page.evaluate(lang=>{document.documentElement.lang=lang;window.sent=[];window.ipc={postMessage:m=>sent.push(JSON.parse(m))};
        window.browserUpdate({tabs:[{id:1,title:'a'},{id:2,title:'b'}],active:0,live_ids:[1,2],url:'https://a.invalid/',window_count:1,split:{panes:[1,2],focus:'first',axis:'horizontal',percent:50,urls:['https://a.invalid','https://b.invalid']}});},lang);
      const factory=await page.evaluateHandle(fs.readFileSync('ui/split-heading-control.js','utf8'));
      const ui=await factory.evaluateHandle(f=>f(document.querySelector('#split-view .split-actions'),cmd=>window.ipc.postMessage(JSON.stringify(cmd))));
      const render=(revision,status)=>ui.evaluate((u,v)=>u.render(v),{revision,status});
      const toggle=page.locator('[data-sync-toggle]'),align=page.locator('[data-sync-align]');
      await render('1','unavailable');assert.equal(await toggle.isVisible(),false);
      await render('2','off');assert(await toggle.isVisible(),'eligible toggle');
      assert.equal(await toggle.getAttribute('aria-pressed'),'false');
      assert.equal(await toggle.getAttribute('aria-label'),lang==='en'?'Link headings in Split View':'Связать заголовки в двух панелях');
      await toggle.focus();await page.keyboard.press('Space');
      assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'heading_sync',operation:{kind:'set',revision:'2',enabled:true}});
      assert.equal(await toggle.getAttribute('aria-pressed'),'false'); // Not optimistic.
      await render('3','on');
      assert.match(await toggle.getAttribute('title'),lang==='en'?/manual/i:/вручную/i);
      const fit=await page.locator('#split-view .split-actions').evaluate(el=>{
        const visible=[...el.querySelectorAll('button,input,select')].filter(n=>n.getClientRects().length);
        return visible.every(n=>{const b=n.getBoundingClientRect();return b.width>0&&b.left>=0&&b.right<=innerWidth});
      });
      assert(fit,lang+' split controls must fit '+width);
      await align.focus();await page.keyboard.press('Enter');
      assert.deepEqual(await page.evaluate(()=>sent.at(-1)),{action:'heading_sync',operation:{kind:'align',revision:'3'}});
      // A thumb press started on the previous document cannot act on the replacement.
      const box=await toggle.boundingBox(); await page.mouse.move(box.x+box.width/2,box.y+box.height/2);await page.mouse.down();
      const n=await page.evaluate(()=>sent.length);
      await render('4','off');await page.mouse.up();assert.equal(await page.evaluate(()=>sent.length),n);
      await render('3','on');assert.equal(await toggle.getAttribute('aria-pressed'),'false');
      await render('5','ambiguous');assert.match(await toggle.getAttribute('title'),lang==='en'?/multiple/i:/несколько/i);
      await render('6','unavailable');assert.equal(await align.isVisible(),false);assert.equal(await toggle.isVisible(),false);
      await page.close();
    }
    console.log('PASS: RU/EN trusted split toolbar, opt-in, keyboard, explicit align, no optimistic status, stale gesture and hidden unavailable control.');
  }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
