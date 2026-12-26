'use strict';
// Count real DOM mutation records instead of noisy wall-clock FPS / RAM measurements.
const assert=require('node:assert/strict');
const fs=require('node:fs');
const {chromium}=require('playwright');
const {execFileSync}=require('node:child_process');
const fixture=require('./rust-fixture.cjs');
const html=name=>fs.readFileSync('ui/'+name+'.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
async function testDock(page,language){
  await page.setContent(language==='en'?english('dock'):html('dock'));
  const m=await page.evaluate(()=>{
    const nav=document.querySelector('nav');
    const order=['new_tab','show_bookmarks','show_history','show_downloads','show_accounts','show_security',
      'show_vpn','show_tools','duplicate_tab','print_page','new_private_window','show_appearance','show_settings'];
    const sidebar={mode:'click',width:264,order,hidden:[]};
    const base={sidebar,position:'left',expanded:false,manual:false,animations:false,appearance:{design:0,theme:0},vpn_enabled:false,vpn_running:false};
    window.dockUpdate(base);
    const button=nav.querySelector('[data-action=new_tab]');
    button.focus();
    let records=new MutationObserver(()=>{});
    records.observe(nav,{childList:true});
    for(let i=0;i<120;i++){
      window.dockUpdate({...base,expanded:i%2===0,manual:i%2===0,
        vpn_running:i%2===0,vpn_enabled:i%2===0});
    }
    const mutations=records.takeRecords().length;
    const retainedFocus=document.activeElement===button;
    records.disconnect();
    const hidden=nav.querySelector('[data-action=show_history]');
    hidden.focus();
    records.observe(nav,{childList:true});
    window.dockUpdate({...base,sidebar:{...sidebar,hidden:['show_history']}});
    const hideOnlyMutations=records.takeRecords().length;
    records.disconnect();
    window.dockUpdate({...base,sidebar:{...sidebar,order:[...order].reverse(),hidden:['show_history']},position:'right'});
    const labelCorrect=document.getElementById('drawer-toggle').getAttribute('aria-label')===(document.documentElement.lang==='en'?'Expand sidebar':'Развернуть панель');
    const realOrder=Array.from(nav.querySelectorAll('[data-action]'),b=>b.dataset.action);
    const expectedOrder=order.filter(id=>id!=='show_vpn').reverse();
    const hiddenApplied=hidden.hidden;
    const sideApplied=document.body.dataset.side==='right';
    return {mutations,hideOnlyMutations,retainedFocus,hiddenApplied,sideApplied,labelCorrect,correctOrder:JSON.stringify(realOrder)===JSON.stringify(expectedOrder)};
  });
  assert(m.hiddenApplied&&m.sideApplied&&m.correctOrder&&m.labelCorrect,'real dock layout changes must still apply');
  console.log('dock '+JSON.stringify(m));
  assert.equal(m.mutations,0,'unrelated dock snapshots must not move existing buttons');
  assert(m.retainedFocus,'unrelated snapshots must not blur a focused button');
  assert.equal(m.hideOnlyMutations,0,'hiding without reordering must not move existing buttons');
}

async function testToolbar(page,language){
  await page.setContent(language==='en'?english('toolbar'):html('toolbar'));
  const m=await page.evaluate(()=>{
    const tabs=Array.from({length:48},(_,i)=>({id:i+1,title:'Example tab '+i}));
    const base={tabs,active:0,live_ids:[1,2],url:'https://example.test/',appearance:{design:0,theme:0},window_count:1,
      current_profile:'main',current_workspace:0,site_host:'example.test',network_blocking:true,vpn_selected:0,
      vpn_nodes:Array.from({length:64},(_,i)=>'Example server '+i),
      vpn_details:Array.from({length:64},(_,i)=>'Test transport '+i)};
    window.browserUpdate(base);
    const stableIds=['dim-value','workspace-label','mode-badge','toggle-network-blocking','toggle-auto-discard','cycle-memory-mode',
      'toggle-cosmetic-filter','window-maximize','settings-performance-state','tools-memory-summary','vpn-status','vpn-description',
      'vpn-scope-status','vpn-probe-result','vpn-probe','vpn-import','vpn-import-note','vpn-power-label'];
    // Restrict observer to text under stable labels; loading/tab title are expected to change.
    const labels=new MutationObserver(()=>{});
    for(const id of stableIds)labels.observe(document.getElementById(id),{childList:true,subtree:true,characterData:true});
    for(let i=0;i<120;i++)window.browserUpdate({...base,loading:i%2===0,tabs:tabs.map((tab,j)=>j===47?{...tab,title:'Changed '+i}:tab)});
    const mutations=labels.takeRecords().length;
    labels.disconnect();
    const list=document.getElementById('vpn-server-list');
    const row=list.children[30];
    window.openPanel('vpn');
    list.children[18].click();
    window.browserUpdate({...base,loading:true});
    const localSelectionPreserved=document.getElementById('vpn-server').value==='18';
    row.focus();
    const listObserver=new MutationObserver(()=>{});
    listObserver.observe(list,{childList:true});
    window.browserUpdate({...base,vpn_selected:30,vpn_enabled:true,vpn_running:true});
    const selectionMutations=listObserver.takeRecords().length;
    listObserver.disconnect();
    const selectionRetained=list.children[30]===row;
    const selectedFocus=document.activeElement===row;
    const selectedApplied=row.classList.contains('selected')&&document.getElementById('vpn-server').value==='30';
    const english=document.documentElement.lang==='en';
    const connected=document.getElementById('vpn-status').textContent===(english?'Tunnel running':'Туннель запущен')&& !document.getElementById('vpn-probe').disabled;
    const changed=[...base.vpn_nodes];changed[30]='Replacement server';
    window.browserUpdate({...base,vpn_nodes:changed,vpn_details:base.vpn_details.map((d,i)=>i===30?'Replacement transport':d),vpn_selected:30,private_mode:true,maximized:true,auto_discard:true});
    const realChangeApplied=list.children[30].title==='Replacement server'&&
      document.getElementById('vpn-selected-detail').textContent==='Replacement transport'&&
      document.getElementById('vpn-power').disabled&&
      document.getElementById('window-maximize').textContent==='❐'&&
      document.getElementById('settings-performance-state').textContent.includes(english?'on':'включена');
    return {mutations,selectionMutations,selectionRetained,selectedFocus,selectedApplied,localSelectionPreserved,connected,realChangeApplied};
  });
  assert(m.connected&&m.realChangeApplied,'genuine server/private/memory/window state changes must still render');
  console.log('toolbar '+JSON.stringify(m));
  assert.equal(m.mutations,0,'load and tab title changes must not rewrite unrelated labels');
  assert.equal(m.selectionMutations,0,'selecting existing VPN server must not rebuild unchanged list');
  assert(m.selectionRetained&&m.selectedFocus&&m.selectedApplied&&m.localSelectionPreserved);
}
function english(name){
  const args=['en',name];
  return process.env.LITERUST_CONTROLS_FIXTURE_EXE
    ?execFileSync(process.env.LITERUST_CONTROLS_FIXTURE_EXE,args,{encoding:'utf8'})
    :fixture('security_controls',...args);
}
(async()=>{
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||undefined});
  let failed=0;
  try{
    for(const language of ['ru','en'])for(const test of [testDock,testToolbar]){
      const page=await browser.newPage({viewport:{width:980,height:760},offline:true,reducedMotion:'reduce'});
      const errors=[];page.on('pageerror',e=>errors.push(e.message));
      try{await test(page,language);assert.deepEqual(errors,[]);console.log('PASS '+language+' '+test.name);}
      catch(e){failed++;console.error('FAIL '+language+' '+test.name+': '+e.message);}
      finally{await page.close();}
    }
  }finally{await browser.close();}
  if(failed)process.exitCode=1;
})().catch(err=>{console.error(err);process.exitCode=1;});
