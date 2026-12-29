'use strict';
// Generated Rust Home HTML, not a recreated mock. Abort all requests BEFORE
// setting the document, including the deliberate old-default negative control.
const assert=require('node:assert/strict'),fs=require('node:fs');
const {chromium}=require('playwright');
const path=process.argv[2];
assert(path && process.argv.length===3 && process.env.LITERUST_CHROMIUM,'Expected generated Home fixture log and local Chromium');
assert(fs.statSync(path).size<1024*1024,'Oversized Home fixture log');
const text=fs.readFileSync(path,'utf8'),docs=new Map();
for(const s of text.split(/\r?\n/)){
  const m=/^MANY_HOME (named|ordinary|legacy) ([A-Za-z0-9+/=]+)$/.exec(s);
  if(!m)continue;
  assert(!docs.has(m[1]));const data=Buffer.from(m[2],'base64');assert(data.length<200000&&data.toString('base64')===m[2]);
  docs.set(m[1],data.toString('utf8'));
}
assert.deepEqual([...docs.keys()],['named','ordinary','legacy']);
assert.match(text,/test result: ok\. 1 passed; 0 failed/);
(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_CHROMIUM,args:['--disable-background-networking','--disable-component-update','--disable-sync']});
  try{
    for(const [name,html] of docs){
      const context=await browser.newContext({viewport:{width:1366,height:1000}}),aborted=[],attempts=[];
      // This prevents network access even for the deliberately bad legacy case.
      await context.route('**/*',async route=>{aborted.push(route.request().url());await route.abort('blockedbyclient');});
      const page=await context.newPage(),errors=[];
      page.on('request',r=>attempts.push(r.url()));page.on('pageerror',e=>errors.push(e.message));
      // Intercept remote image assignments themselves before the browser can
      // schedule lazy loading. This also captures the precise negative
      // control on offline headless runtimes that refuse such loads before
      // a Playwright network request event. The independent route guard
      // remains active for every other possible request.
      await page.evaluate(()=>{
        window.fixtureBlockedImages=[];
        const d=Object.getOwnPropertyDescriptor(HTMLImageElement.prototype,'src');
        Object.defineProperty(HTMLImageElement.prototype,'src',{...d,set(value){
          if(typeof value==='string'&&/^https?:\/\//i.test(value)){
            window.fixtureBlockedImages.push(value);
            return; // Prevent ANY native request from this source assignment.
          }
          d.set.call(this,value);
        }});
      });
      await page.setContent(html,{waitUntil:'domcontentloaded'});
      await page.waitForFunction(()=>document.readyState==='complete'&&document.querySelector('#clock')!==null&&document.querySelector('#add-quick-site')!==null);
      await page.locator('.shortcuts').scrollIntoViewIfNeeded();
      const expected=name==='legacy'?2:0;
      await page.waitForTimeout(350);
      const blockedImages=await page.evaluate(()=>window.fixtureBlockedImages);
      assert(Array.isArray(blockedImages),'Pre-document network source guard must survive local document creation');
      // Both layers enforce no external HTTP: interception before assignment,
      // plus route.abort on all actual requests should an unexpected path exist.
      assert.deepEqual(attempts,[]);assert.deepEqual(aborted,[]);
      assert.equal(page.url(),'about:blank');assert.deepEqual(errors,[]);
      const tiles=await page.locator('.shortcuts .tile-wrap').count();
      if(!expected){
        assert.equal(tiles,0,'Explicit empty Home must replace static legacy shortcuts');
        assert.equal(await page.locator('.shortcuts img, img.wallpaper, img[src^="http"]').count(),0);
        assert.deepEqual(blockedImages,[]);
      }else{
        assert.equal(tiles,2,'Negative control must restore two legacy tiles');
        const old=['https://www.google.com/favicon.ico','https://www.youtube.com/favicon.ico'].sort();
        assert.deepEqual([...blockedImages].sort(),old);
      }
      console.log('Chromium '+browser.version()+' '+name+': '+tiles+' tiles, '+attempts.length+' network requests, '+blockedImages.length+' remote image assignments blocked before request, '+aborted.length+' route aborts, no navigation');
      await context.close();
    }
  }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
