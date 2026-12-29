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
 // The old review remains visible while the host prepares a new serial.
 // Keep must remain explicitly usable; it echoes that still-presented serial.
 assert.equal(await p.evaluate(()=>document.activeElement.id),'smart-close-keep');
 assert.equal(await p.locator('#smart-close-keep').isEnabled(),true);
 await p.keyboard.press('Escape');
 assert.equal(await p.locator('#smart-close-dialog').isVisible(),false);
 assert.deepEqual(await p.evaluate(()=>window.sent.filter(x=>x.action.includes('close_decision')).slice(-2)),[
  {action:'window_close_decision',window:'41',serial:'9007199254740993',close:true},
  {action:'window_close_decision',window:'41',serial:'9007199254740993',close:false}
 ]);
 console.log('PASS: Keep/Escape during the old visibly pending review echoes its original presented serial');
 // Test the actual Chromium accessibility tree, not merely the DOM's
 // aria attribute: unnamed paragraph inventory used to vanish from UIA.
 const c=await p.context().newCDPSession(p);
 await c.send('Accessibility.enable');
 const axFor=async selector=>{
   const {root}=await c.send('DOM.getDocument');
   const {nodeId}=await c.send('DOM.querySelector',{nodeId:root.nodeId,selector});
   assert.ok(nodeId,selector);
   const {node}=await c.send('DOM.describeNode',{nodeId});
   const {nodes}=await c.send('Accessibility.getFullAXTree');
   return nodes.find(n=>n.backendDOMNodeId===node.backendNodeId);
 };
 const expected='Tab 2: unknown',extra='Tab 1: unknown · Tab 2: unknown';
 const prompt=(text,serial,windowId='41',blocked=false,lang='en')=>{
   const payload={scope:'window',window:windowId,serial,
     title:lang==='en'?'Before closing this window':'Перед закрытием окна',text,
     keep:lang==='en'?'Keep':'Оставить',close:lang==='en'?'Close window':'Закрыть окно',blocked};
   return p.evaluate(prompt=>window.smartClosePrompt(prompt),payload);
 };
 const assertNamedInventory=async (text,title='Before closing this window')=>{
   const group=await axFor('#smart-close-text');
   assert.ok(group&&!group.ignored,'inventory must be exposed');
   assert.equal(group.role.value,'group','visible inventory needs a named UIA-mappable role');
   assert.equal(group.name.value,text,'complete accessible name must equal all visible rows, without a prefix fallback');
   const dialog=await axFor('#smart-close-dialog');
   assert.equal(dialog.name.value,title);
   assert.equal(dialog.description.value,text);
   assert.equal(await inventory.textContent(),text);
   assert.equal(await inventory.isVisible(),true);
   const visibleSource=inventory.locator('#smart-close-inventory-value');
   assert.equal(await visibleSource.count(),1);
   assert.equal(await visibleSource.isVisible(),true);
   assert.equal(await inventory.getAttribute('aria-labelledby'),'smart-close-inventory-value');
   assert.equal(await inventory.getAttribute('aria-label'),null,'no separate cached label');
   assert.equal(await visibleSource.textContent(),text);
   assert.equal(await p.evaluate(()=>document.activeElement.id),'smart-close-keep');
 };
 const decisions=()=>p.evaluate(()=>window.sent.filter(x=>x.action.includes('close_decision')));
 const prior=await decisions();
 await prompt(expected,'9007199254740994');await assertNamedInventory(expected);
 // A replacement review must expose every row. An earlier matching name
 // cannot survive a new revision or conceal a second unknown/busy row.
 await prompt(extra,'9007199254740995','41',true);await assertNamedInventory(extra);
 assert.equal(await p.locator('#smart-close-confirm').isDisabled(),true);
 await p.evaluate(()=>document.getElementById('smart-close-confirm').click());
 assert.deepEqual(await decisions(),prior);
 await prompt('Tab 2: unknown · Saving notes','9007199254740996','41',true);
 await assertNamedInventory('Tab 2: unknown · Saving notes');
 const longInventory=Array.from({length:24},(_,i)=>'Tab '+(i+1)+': unknown').join(' · ');
 await prompt(longInventory,'9007199254741010','41',true);await assertNamedInventory(longInventory);
 assert.ok(await inventory.evaluate(el=>el.scrollHeight>el.clientHeight),'named group preserves separate inventory scrolling');
 const ruInventory='Вкладка 2: не проверено · Сохранение заметок';
 await prompt(ruInventory,'9007199254741011','41',true,'ru');await assertNamedInventory(ruInventory,'Перед закрытием окна');

 // Keep visible text literal, including hostile-looking strings; there is
 // no second offscreen or separately maintained copy of the inventory.
 const literal='Tab 2: unknown <img src=x onerror=alert(5)>';
 await prompt(literal,'9007199254740997');await assertNamedInventory(literal);
 assert.equal(await inventory.locator('img').count(),0);
 const rejectAndClear=async (serial,owner)=>{
   await prompt(expected,serial,owner);
   assert.equal(await p.locator('#smart-close-dialog').isVisible(),false);
   assert.equal(await inventory.textContent(),'');
   const ax=await axFor('#smart-close-text');
   assert.ok(!ax||ax.ignored,'closed review must not remain an accessible named inventory');
   await p.evaluate(()=>document.getElementById('smart-close-confirm').click());
   assert.deepEqual(await decisions(),prior);
 };
 await rejectAndClear('9007199254740998',41); // malformed owner
 await prompt(expected,'9007199254740999');await assertNamedInventory(expected);
 await rejectAndClear(17,'41'); // malformed revision
 await prompt(expected,'9007199254741020');await assertNamedInventory(expected);
 await rejectAndClear(null,'41'); // missing revision
 await prompt(expected,'9007199254741021');await assertNamedInventory(expected);
 await rejectAndClear('9007199254741022',null); // missing owner
 await prompt(expected,'9007199254741000','42');await assertNamedInventory(expected);
 await p.evaluate(()=>window.smartCloseDismiss());
 assert.equal(await inventory.textContent(),'');
 assert.equal(await p.locator('#smart-close-dialog').isVisible(),false);
 await p.evaluate(()=>document.getElementById('smart-close-confirm').click());
 assert.deepEqual(await decisions(),prior);
 await prompt(expected,'9007199254741001','42');await assertNamedInventory(expected);
 await p.locator('#smart-close-confirm').click();
 assert.deepEqual(await decisions(),[...prior,{action:'window_close_decision',window:'42',serial:'9007199254741001',close:true}]);
 await p.evaluate(()=>window.smartCloseDismiss());
 await c.detach();
 console.log('PASS: exact visible named inventory in real Chromium AX; complete revisions, extra rows, literal text, invalid owner/revision and dismissed review');
 assert.equal(await p.evaluate(()=>window.windowCloseDrafts()),0);
 await p.evaluate(()=>{
   const el=document.querySelector('#browser-home_url'); el.value='https://secret.invalid/private';el.dispatchEvent(new Event('input'));
   Object.defineProperty(el,'value',{get(){throw Error('inventory read a setting value')}});
 });
 assert.equal(await p.evaluate(()=>window.windowCloseDrafts()),1);
 console.log('PASS: window-only intent; Keep / Escape default; guarded close disabled; exact ticket; known settings draft counted without reading it');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
