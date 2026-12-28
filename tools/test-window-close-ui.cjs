const {chromium}=require('playwright'),fs=require('node:fs'),assert=require('node:assert/strict');
(async()=>{
 const browser=await chromium.launch({executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE,headless:true});
 try{
 const p=await browser.newPage({viewport:{width:390,height:108}});
 const raw=fs.readFileSync('ui/toolbar.html','utf8');
 await p.setContent(raw.replace('/* APPEARANCE_SCRIPT */',()=>fs.readFileSync('ui/appearance.js','utf8')));
 const open=(blocked,lang='en')=>p.evaluate(({blocked,lang})=>{
   window.sent??=[];window.ipc={postMessage:s=>window.sent.push(JSON.parse(s))};
   window.smartClosePrompt({scope:'window',window:'41',serial:'9007199254740993',title:lang==='en'?'Review this window':'Проверьте это окно',
    text:Array.from({length:24},(_,i)=>'Tab '+(i+1)+': status unknown').join(' · '),keep:lang==='en'?'Keep':'Оставить',close:lang==='en'?'Close window':'Закрыть окно',blocked});
 },{blocked,lang});
 await open(true);
 assert.equal(await p.locator('#smart-close-confirm').isDisabled(),true,'hard guards cannot offer a usable Close window');
 assert.equal(await p.evaluate(()=>document.activeElement.id),'smart-close-keep');
 const inventory=p.locator('#smart-close-text');
 assert.ok(await inventory.evaluate(el=>el.scrollHeight>el.clientHeight),'long inventory scrolls separately so controls never leave view');
 for(const id of ['smart-close-keep','smart-close-confirm']){
   const r=await p.locator('#'+id).boundingBox();assert.ok(r&&r.y>=0&&r.y+r.height<=108,id);
 }
 await p.keyboard.press('Escape');
 await open(false,'ru');await p.locator('#smart-close-confirm').click();
 assert.equal(await p.locator('#smart-close-dialog').isVisible(),true,'trusted modal must remain until re-verification finishes');
 assert.equal(await p.locator('#smart-close-confirm').isDisabled(),true);
 await p.evaluate(()=>document.getElementById('smart-close-confirm').click());
 assert.deepEqual(await p.evaluate(()=>window.sent.filter(x=>x.action.includes('close_decision'))),[
  {action:'window_close_decision',window:'41',serial:'9007199254740993',close:false},
  {action:'window_close_decision',window:'41',serial:'9007199254740993',close:true}
 ]);
 assert.equal(await p.evaluate(()=>window.windowCloseDrafts()),0);
 await p.evaluate(()=>{
   const el=document.querySelector('#browser-home_url'); el.value='https://secret.invalid/private';el.dispatchEvent(new Event('input'));
   Object.defineProperty(el,'value',{get(){throw Error('inventory read a setting value')}});
 });
 assert.equal(await p.evaluate(()=>window.windowCloseDrafts()),1);
 console.log('PASS: window-only intent; Keep / Escape default; guarded close disabled; exact ticket; known settings draft counted without reading it');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
