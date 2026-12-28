'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs'),{chromium}=require('playwright');
const read=p=>fs.readFileSync(p,'utf8');
const html=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',read('ui/appearance.js')).replace('/* WORK_ITEMS_SCRIPT */',read('ui/work-items.js')).replace('/* WORK_ITEMS_CSS */',read('ui/work-items.css')).replace('/* PAGE_EVIDENCE_SCRIPT */',read('ui/page-evidence-panel.js'));
(async()=>{const browser=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM});try{
for(const [lang,width] of [['en',1120],['ru',390]]){
 const p=await browser.newPage({viewport:{width,height:850}}),network=[],errors=[];
 p.on('request',r=>network.push(r.url()));p.on('pageerror',e=>errors.push(e.message));
 await p.goto('about:blank');await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};});
 await p.setContent(html.replace(/<html(?: lang="[^"]*")?>/,'<html lang="'+lang+'">'));
 await p.evaluate(lang=>{document.documentElement.lang=lang;window.browserUpdate({...state,current_workspace:1});window.openPanel('work-center');},lang);
 const items=[{id:7,revision:2,done:false,data:{kind:'task',title:'Public goal',checklist:[{text:'Read',checked:false}]}}];
 const panel={private_mode:false,context_key:'w:1',items,now:101,goal_edit:{revision:0,goal:null,tab:33,marked:false,other:false,linked:[]},annotations:[12]};
 const update=s=>p.evaluate(s=>window.workCenterUpdate(s),s);
 await update(panel);
 const activate=p.locator('[data-wi-action="activate-goal"]');
 assert.equal(await activate.count(),1,'explicit activation must exist');
 await activate.click();let sent=await p.evaluate(()=>window.sent.at(-1));
 assert.deepEqual(sent,{action:'goal_edit',request:sent.request,context_key:'w:1',edit:{op:'select',goal:7,item_revision:2,revision:0}});
 await p.evaluate(r=>window.workItemsAck({request:r,ok:true}),sent.request);
 panel.goal_edit={...panel.goal_edit,goal:7,revision:1};await update(panel);
 assert(await p.locator('[data-annotated-id="12"]').isVisible());
 await p.locator('[data-wi-action="link-goal"]').click();sent=await p.evaluate(()=>window.sent.at(-1));
 assert.deepEqual(sent.edit,{op:'link',goal:7,revision:1,item_revision:2,tab:33});
 await p.evaluate(r=>window.workItemsAck({request:r,ok:false}),sent.request);
 assert(await p.locator('[data-wi-action="link-goal"]').isEnabled());
 panel.goal_edit={...panel.goal_edit,revision:2,marked:true,linked:[1]};await update(panel);
 assert(await p.locator('[data-wi-action="unlink-goal"]').isVisible());
 await p.evaluate(()=>window.browserUpdate({...state,tabs:[{id:33,title:'A'}],active:0,url:'https://site.invalid/',current_workspace:1,private_mode:false,goal_summary:{title:'Public goal',checked:0,total:1,linked:1,marked:true}}));
 const badge=p.locator('#work-center-shortcut');
 if(width===390){
   const layout=await p.evaluate(()=>({address:document.getElementById('address').getBoundingClientRect().width,
     clipped:[...document.querySelectorAll('.controls>button')].filter(x=>x.getBoundingClientRect().width&&x.getBoundingClientRect().right>innerWidth+1).map(x=>x.id)}));
   assert(layout.address>=100,'Active-goal toolbar leaves too little typing space: '+layout.address);assert.deepEqual(layout.clipped,[]);
 }
 assert(await p.locator('[data-annotated-id="12"] button').count(),'annotated reference must lead to local record, never navigate');
 await p.locator('[data-annotated-id="12"] button').click();
 assert(await p.locator('#page-evidence').isVisible());
 await p.evaluate(()=>window.pageEvidenceUpdate({private_mode:false,supported:true,scope:'w:1',entries:[{id:12,kind:'quote',source:'https://fixture.invalid/local',literal:'stored',annotation:'stored note'}]}));
 assert.equal(await p.evaluate(()=>document.activeElement.closest('[data-evidence-id]')?.dataset.evidenceId),'12');
 assert(!(await p.evaluate(()=>window.sent)).some(s=>['page_evidence','navigate','new_tab','work_items_open'].includes(s.action)));

 assert.match(await badge.getAttribute('aria-label'),/Public goal/);assert(await badge.isVisible());
 await p.evaluate(()=>window.openPanel('work-center'));await p.locator('#checkpoint-view').click();
 await p.evaluate(()=>window.openPanel(null));await badge.click();await update(panel);
 assert(await p.locator('#work-items-root').isVisible(),'goal shortcut must reveal the current task, not the last-viewed checkpoint panel');
 assert.equal(await p.evaluate(()=>document.activeElement.closest('[data-work-id]')?.dataset.workId),'7');
 await p.locator('[data-wi-mode="unfinished"]').click();assert.equal(await p.locator('[data-annotated-id]').count(),1);
 await p.evaluate(()=>window.browserUpdate({...state,current_workspace:2,goal_summary:null}));
 assert.equal(await p.locator('[data-annotated-id]').count(),0,'a workspace switch must remove earlier local note references before the panel is reopened');
 await p.evaluate(()=>window.browserUpdate({...state,private_mode:true,goal_summary:null}));await update({private_mode:true});
 assert.doesNotMatch(await badge.getAttribute('aria-label'),/Public goal/);
 assert.equal(await p.locator('[data-annotated-id]').count(),0);
 assert.equal(await p.locator('[data-wi-action="link-goal"]').count(),0);
 assert.deepEqual(errors,[]);assert.deepEqual(network,[]);await p.close();console.log('PASS',lang,width,'manual activation, CAS payload, rejection, mark, note ref, accessible private reset');
}
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1});
