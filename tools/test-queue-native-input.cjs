'use strict';
// Chromium preflight for the exact segmented-date keyboard stream used by the
// owned Windows fixture. Synthetic toolbar bridge; NOT WebView2 or DPAPI proof.
const assert=require('node:assert/strict');
const {chromium}=require('playwright');
const keys=require('./queue-datetime-keys.json');
async function press(c,k){
 const digit=/^[012]$/.test(k),letter=k==='a',print=digit||letter;
 const key=k==='SelectAll'?'a':k,code=digit?'Digit'+k:letter||k==='SelectAll'?'KeyA':k;
 const vk=digit?k.charCodeAt(0):letter||k==='SelectAll'?65:k==='Tab'?9:NaN;
 assert(Number.isFinite(vk));
 const base={key,code,windowsVirtualKeyCode:vk,modifiers:k==='SelectAll'?2:0};
 await c.send('Input.dispatchKeyEvent',{...base,type:print?'keyDown':'rawKeyDown',...(print?{text:k}:{})});
 await c.send('Input.dispatchKeyEvent',{...base,type:'keyUp'});
}
(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE});
 try{
  for(const [locale,timezoneId,utc] of [['en-US','America/Los_Angeles',Date.UTC(2002,0,1,9,1,1)/1000],['en-GB','Europe/London',Date.UTC(2002,0,1,1,1,1)/1000],['ru-RU','Asia/Kolkata',Date.UTC(2001,11,31,19,31,1)/1000]]){
   const page=await b.newPage({locale,timezoneId}),network=[];
   page.on('request',r=>network.push(r.url()));
   await page.setContent('<main id="items"></main>');await page.addScriptTag({path:'ui/work-items.js'});
   await page.evaluate(()=>{
    window.commands=[];window.trusted=[];window.api=LiteRustWorkItems.mount(document.querySelector('main'),{send:(name,payload)=>window.commands.push({name,payload})});
    api.update({private_mode:false,context_key:'synthetic',now:1600000000,items:[]});
   });
   await page.locator('[data-wi-mode=deferred]').click();await page.locator('.wi-new:not([hidden])').click();
   const c=await page.context().newCDPSession(page);
   for(const [sel,text] of [['.wi-form input[maxlength="512"]','One reminder'],['.wi-form input[type=url]','http://127.0.0.1:12345/synthetic/deferred'],['.wi-form input[maxlength="2048"]','After fixture lunch']]){
    await page.locator(sel).click();await c.send('Input.insertText',{text});
   }
   await page.evaluate(()=>document.addEventListener('keydown',e=>window.trusted.push(e.isTrusted),true));
   for(const k of ['Tab',...keys])await press(c,k);
   assert.equal(await page.locator('input[type=datetime-local]').inputValue(),'2002-01-01T01:01:01');
   assert.equal((await page.evaluate(()=>trusted)).length,keys.length+1);
   assert((await page.evaluate(()=>trusted)).every(x=>x===true));
   await page.locator('.wi-form button[type=submit]').click();
   const sent=await page.evaluate(()=>commands);assert.equal(sent.length,1);
   const [evt]=sent;assert.equal(evt.name,'work_items_mutate');
   assert.deepEqual(evt.payload.mutation,{op:'create',data:{kind:'deferred',title:'One reminder',url:'http://127.0.0.1:12345/synthetic/deferred',context:'After fixture lunch',due_at:utc}});
   assert.deepEqual(network,[]);
   await page.close();console.log('PASS real trusted Chromium keys: '+locale+' '+timezoneId+' → '+utc+' without HTTP');
  }
 }finally{await b.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
