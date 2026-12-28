'use strict';
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const read=p=>fs.readFileSync(p,'utf8');
const markup=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',read('ui/appearance.js'))
.replace('/* WORK_ITEMS_CSS */',read('ui/work-items.css'))
.replace('/* CHECKPOINT_CSS */',read('ui/task-checkpoint.css'))
.replace('/* WORK_ITEMS_SCRIPT */',read('ui/work-items.js'))
.replace('/* WORK_REMINDERS_SCRIPT */',read('ui/work-reminders.js'))
.replace('/* CHECKPOINT_SCRIPT */',read('ui/task-checkpoint.js'));
const work={private_mode:false,context_key:'owned:one',preview_key:'1',now:1000,
items:[{id:1,revision:1,done:false,data:{kind:'task',title:'Checkpoint fixture task',checklist:[]}}],
entries:[],active_tabs:[{title:'A',url:'https://example.invalid/a',address_shortened:false,scroll_available:false}]};
(async()=>{
 const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});
 try{
 for(const width of [390,1120]){
 const p=await browser.newPage({viewport:{width,height:850}}),errors=[],requests=[];
 p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>requests.push(r.url()));
 await p.addInitScript(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};});
 await p.goto('about:blank');await p.setContent(markup);
 await p.evaluate(()=>window.browserUpdate({...state,tabs:[{id:1,title:'A'}],active:0,url:'https://example.invalid/a',private_mode:false,window_count:1,current_workspace:0}));
 if(width===1120) await p.locator('#work-center-shortcut').click();
 else {await p.evaluate(()=>window.openPanel('tools'));await p.locator('#tool-work-center').click();}
 assert(await p.locator('#work-center').isVisible());
 // The timer/foreground decision belongs to the native host. Only aggregate UI crosses this boundary.
 assert.equal(await p.evaluate(()=>typeof window.workReminderUpdate),'function');
 await p.evaluate(()=>window.openPanel(null));
 await p.locator("#address").focus();
 await p.evaluate(()=>window.workReminderUpdate({available:true,quiet:false,count:2,ticket:1}));
 assert(await p.locator("#address").evaluate(e=>document.activeElement===e));
 const badge=p.locator('#work-due-badge');assert(await badge.isVisible());assert.equal(await badge.textContent(),'2');
 assert(await p.locator('#work-center').isHidden()); // no automatic opening or focus theft
 const before=await p.evaluate(()=>window.sent.length);
 await p.evaluate(()=>window.workReminderUpdate({available:true,quiet:false,count:2,ticket:1}));
 assert.equal(await p.evaluate(()=>window.sent.length),before);
 await badge.click();assert(await p.locator('#work-center').isVisible());assert(await p.locator('#work-due-dismiss').isVisible());
 await p.locator('#work-due-dismiss').click();
 assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:'work_reminders_dismiss',ticket:1});
 await p.evaluate(()=>window.workReminderUpdate({available:true,quiet:false,count:0,ticket:2}));
 assert(await badge.isHidden());await p.locator('#work-due-quiet').click();
 assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:'work_reminders_quiet',quiet:true,ticket:2});
 await p.evaluate(()=>window.workReminderUpdate({available:true,quiet:true,count:0,ticket:3}));assert(await badge.isHidden());
 await p.evaluate(()=>window.workReminderUpdate({available:false,quiet:false,count:0,ticket:4}));
 assert(await p.locator('#work-due-tools').isHidden());assert.equal(await badge.textContent(),'');
 const sent=await p.evaluate(()=>window.sent);
 assert(sent.some(x=>x.action==='appearance_panel'&&x.name==='work-center'&&x.open===true));
 await p.evaluate(work=>window.workCenterUpdate(work),work);
 assert(await p.getByText('Checkpoint fixture task',{exact:true}).isVisible());
 await p.locator('#checkpoint-view').click();
 assert(await p.locator('#checkpoint-root').isVisible());
 assert(await p.locator('#work-items-root').isHidden());
 await p.locator('#work-items-view').click();
 assert(await p.getByText('Checkpoint fixture task',{exact:true}).isVisible());
 await p.evaluate(()=>window.workCenterUpdate({private_mode:true,items:[],entries:[],now:1000}));
 assert.equal(await p.getByText('Checkpoint fixture task',{exact:true}).count(),0);
 await p.evaluate(()=>{
   window.workReminderUpdate({available:true,quiet:false,count:3,ticket:5});
   window.browserUpdate({...state,private_mode:true});
   window.workReminderUpdate({available:true,quiet:false,count:3,ticket:5}); // stale ordinary callback
 });
 assert(await badge.isHidden());assert.equal(await badge.textContent(),'');assert(await p.locator('#work-due-tools').isHidden());
 assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);
 assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
 await p.close();console.log('PASS trusted toolbar work center',width);
 }
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
