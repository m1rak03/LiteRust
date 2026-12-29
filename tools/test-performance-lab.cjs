const assert = require('node:assert/strict');
const fs = require('node:fs');
const {chromium} = require('playwright');
function localize(source,lang){
  if(lang==='ru')return source;
  const dict=new Map();
  for(const line of fs.readFileSync('ui/strings.tsv','utf8').split(/\r?\n/)){
    const tab=line.indexOf('\t');if(tab<0)continue;
    const ru=line.slice(0,tab),en=line.slice(tab+1);
    if(!ru)continue;
    const choices=dict.get(ru[0])||[];choices.push([ru,en]);dict.set(ru[0],choices);
  }
  for(const choices of dict.values())choices.sort((a,b)=>b[0].length-a[0].length);
  const cyr=c=>!!c&&/[\u0400-\u04ff]/.test(c);
  let result='',prev='';
  for(let i=0;i<source.length;){
    const c=source[i];
    const match=!cyr(prev)&&(dict.get(c)||[]).find(([ru])=>source.startsWith(ru,i)&&!cyr(source[i+ru.length]));
    if(match){result+=match[1];i+=match[0].length;prev='';}
    else{result+=c;i++;prev=c;}
  }
  return result.replace('lang="ru"','lang="en"');
}


// These are Lab-only integration regressions. The only double is the native
// measurement receipt already used below; real keyboard and DOM focus are not mocked.
async function checkPolish(page,lang,el){
 const failures=[], expect=(actual,wanted,name)=>{if(actual!==wanted)failures.push(lang+' '+name+': '+JSON.stringify(actual)+' != '+JSON.stringify(wanted));};
 const current=()=>page.evaluate(()=>document.activeElement.id);
 const decimal=lang==='ru'?',':'.';
 await el('refresh').click();
 await page.evaluate(()=>answer({sample:{...sample.sample,private_bytes:21034435,working_set_bytes:44103107,cpu_percent:7.06,memory_coverage:2,cpu_coverage:2,partial_inventory:true}}));
 expect(await el('private').textContent(),'≥ 20 MiB','partial 20.0600004 MiB must never round above its observed amount');
 expect(await el('working').textContent(),'≥ 42 MiB','partial working set must be a conservative bound');
 expect(await el('cpu').textContent(),'≥ 7%','partial CPU must be a conservative bound');
 await el('refresh').click();
 await page.evaluate(()=>answer({sample:{...sample.sample,private_bytes:21034435,working_set_bytes:44103107,cpu_percent:7.06}}));
 expect(await el('private').textContent(),'20'+decimal+'1 MiB','complete memory retains nearest decimal');
 expect(await el('working').textContent(),'42'+decimal+'1 MiB','complete working set retains nearest decimal');
 expect(await el('cpu').textContent(),'7'+decimal+'1%','complete CPU retains nearest decimal');
 await el('refresh').click();
 await page.evaluate(()=>answer({sample:{...sample.sample,private_bytes:1048575,working_set_bytes:1048575,cpu_percent:0.099,process_count:1,memory_coverage:1,cpu_coverage:1,partial_inventory:false}}));
 expect(await el('private').textContent(),'≥ 0'+decimal+'9 MiB','host-only lower bound cannot round to 1 MiB');
 expect(await el('working').textContent(),'≥ 0'+decimal+'9 MiB','host-only working bound');
 expect(await el('cpu').textContent(),'≥ 0%','host-only CPU floor');
 expect(await el('baseline').isDisabled(),true,'host-only must not compare');
 // Incomplete coverage without an inventory warning still needs a bound;
 // the complete CPU metric in the same receipt must keep nearest rounding.
 await el('refresh').click();
 await page.evaluate(()=>answer({sample:{...sample.sample,private_bytes:9007199254740991,working_set_bytes:9007199254740990,cpu_percent:7.06,memory_coverage:2}}));
 const huge='≥ '+new Intl.NumberFormat(lang,{maximumFractionDigits:1}).format(8589934591.9)+' MiB';
 expect(await el('private').textContent(),huge,'safe-integer upper edge has an exact conservative tenth');
 expect(await el('working').textContent(),huge,'large partial working set remains a conservative bound');
 expect(await el('cpu').textContent(),'7'+decimal+'1%','complete CPU keeps nearest rounding when memory is partial');

 const startAndTab=async()=>{
   await el('start').focus();await page.keyboard.press('Enter');await page.keyboard.press('Tab');
   expect(await current(),'lab-stop','keyboard navigation reaches Stop while running');
   return page.evaluate(()=>sent.filter(x=>x.action==='performance_lab_sample').at(-1));
 };
 const frame=()=>page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>r())));
 const interrupted=await startAndTab();await page.keyboard.press('Enter');await frame();
 expect(await current(),'lab-start','keyboard Stop restores initiating control, not BODY');
 const count=await el('history').locator('li').count();
 await page.evaluate(t=>performanceLabReply({...sample,...t}),interrupted);
 expect(await current(),'lab-start','late stopped reply must not take focus');expect(await el('history').locator('li').count(),count,'late stopped reply must not append');
 await el('refresh').focus();await page.keyboard.press('Enter');await page.keyboard.press('Tab');
 expect(await current(),'lab-stop','keyboard Stop before natural completion');
 await page.evaluate(()=>answer());await frame();expect(await current(),'lab-refresh','completion restores focused Stop to initiating control');
 await el('start').click();await el('stop').click();await frame();expect(await current()==='lab-start'||await current()==='lab-refresh',false,'pointer Stop must not move focus to another control');
 await el('refresh').click();await page.locator('#performance-lab .close-panel').focus();await page.evaluate(()=>answer());await frame();
 expect(await page.locator('#performance-lab .close-panel').evaluate(e=>document.activeElement===e),true,'completion must not steal focus elsewhere');
 const blurred=await startAndTab();await page.evaluate(()=>window.dispatchEvent(new Event('blur')));await frame();
 expect(await current()==='lab-start'||await current()==='lab-refresh',false,'blur cancellation must not restore focus');await page.evaluate(t=>performanceLabReply({...sample,...t}),blurred);
 expect(await current()==='lab-start'||await current()==='lab-refresh',false,'blurred stale reply cannot restore focus');
 const stale=await startAndTab();await page.evaluate(()=>browserUpdate(base));expect(await page.locator('#performance-lab').isHidden(),true,'leaving scope hides Lab');
 await page.evaluate(t=>performanceLabReply({...sample,...t}),stale);expect(await current().then(id=>id.startsWith('lab-')),false,'old workspace may not restore Lab focus');
 await page.evaluate(()=>{browserUpdate(lab);sent.length=0;});
 return failures;
}
(async()=>{
 const browser=await chromium.launch({headless:true, executablePath:process.env.LITERUST_CHROMIUM});
 try {
  console.log('Chromium '+browser.version()+'; injected native snapshots only');
  const polishFailures=[];
  for(const lang of ['ru','en']){
   const page=await browser.newPage({viewport:{width:390,height:780}});
   const errors=[],requests=[];page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>requests.push(r.url()));
   const tmpl=fs.readFileSync('ui/toolbar.html','utf8');let html=tmpl.replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
   if(fs.existsSync('ui/performance-lab.js'))html=html.replace('/* PERFORMANCE_LAB_SCRIPT */',()=>fs.readFileSync('ui/performance-lab.js','utf8'));
   await page.setContent(localize(html,lang));await page.evaluate(()=>{
    window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
    window.base={tabs:[{id:25,title:'Ordinary'},{id:26,title:'Lab'}],active:0,live_ids:[25],url:'https://example.invalid/',hidden_tools:[],window_count:1,settings_tab:true,service_panel:'settings',current_workspace:7,current_profile:'main'};
    window.lab={...base,active:1,settings_tab:false,service_panel:'performance-lab',url:'literust://performance-lab'};
    window.browserUpdate(base);
    window.sample={ok:true,environment:{build:'0.22.0',runtime:'158.0.1',platform:'windows'},tabs:{total:6,service:1,loaded:3,unloaded:2},sample:{process_count:4,private_bytes:20*1048576,working_set_bytes:42*1048576,memory_coverage:4,cpu_percent:0,cpu_coverage:4,partial_inventory:false}};
    window.answer=(x={},override={})=>{const c=sent.filter(y=>y.action==='performance_lab_sample').at(-1);performanceLabReply({...sample,...c,...x,...override});};
   });
   const entry=page.locator('#open-performance-lab');
   assert.equal(await entry.count(),1,'standalone lab needs an entry in Settings');
   await page.locator('[data-settings-category="performance"]').click();await entry.click();assert.equal(await page.evaluate(()=>sent.at(-1).action),'show_performance_lab');
   await page.evaluate(()=>browserUpdate(lab));const el=id=>page.locator('#lab-'+id);
   assert(await page.locator('#performance-lab').isVisible());
   assert.equal(await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').length),0,'no unsolicited benchmark or sampling');
   assert.equal(await el('private').textContent(),'—');
   const issues=await checkPolish(page,lang,el);polishFailures.push(...issues);console.log(lang+' polish: '+(issues.length?issues.join('; '):'conservative bounds and keyboard focus PASS'));
   assert.match(await page.locator('#lab-content').innerText(),lang==='en'?/does not include separate VPN processes/:/не включает отдельные процессы VPN/,'exact scope, not all processes');
   assert.equal(await page.locator('#lab-title').textContent(),lang==='en'?'Performance Lab':'Лаборатория производительности');
   assert(await page.locator('#lab-title').evaluate(h=>{
     const n=h.firstChild, i=n.textContent.lastIndexOf(' ')+1, r=new Range();
     r.setStart(n,i);r.setEnd(n,n.length);
     return r.getClientRects().length===1;
   }),'heading should wrap between words at 390px, not orphan one letter');
   assert.equal(await el('stop').textContent(),lang==='en'?'Stop measurement':'Остановить замер');
   await el('frames').click();await page.waitForFunction(()=>document.getElementById('lab-frame-result').textContent.includes('n=24'));
   console.log(lang+' live renderer / this panel only: '+await el('frame-result').textContent());
   assert.equal(await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').length),0);
   await el('refresh').click();await page.evaluate(()=>answer());
   assert.equal(await el('private').textContent(),'20 MiB');assert.equal(await el('working').textContent(),'42 MiB');assert.match(await el('cpu').textContent(),/^0\s?%$/);
   assert.equal(await el('loaded').textContent(),'3');assert.equal(await el('unloaded').textContent(),'2');assert.equal(await el('service').textContent(),'1');
   await el('refresh').click();await page.evaluate(()=>answer({sample:{...sample.sample,process_count:1,memory_coverage:1,cpu_coverage:1,partial_inventory:false}}));
   assert(await el('baseline').isDisabled(),'a live WebView2 lab cannot prove full coverage from only the host PID');
   await el('refresh').click();await page.evaluate(()=>answer());
   await el('baseline').click();await el('refresh').click();await page.evaluate(()=>answer({sample:{...sample.sample,private_bytes:22*1048576}}));assert.match(await el('comparison').textContent(),/\+2 MiB/);
   await el('refresh').click();await page.evaluate(()=>answer({sample:{...sample.sample,private_bytes:null,working_set_bytes:null,memory_coverage:0,cpu_coverage:0,cpu_percent:null,partial_inventory:true}}));assert.equal(await el('private').textContent(),'—');assert.doesNotMatch(await el('comparison').textContent(),/[+-]\d+ MiB/);
   await el('refresh').click();await page.evaluate(()=>answer({environment:{...sample.environment,runtime:'160.0.0'}}));assert.doesNotMatch(await el('comparison').textContent(),/[+-]\d+ MiB/);
   await el('refresh').click();await page.evaluate(()=>answer({sample:{...sample.sample,memory_coverage:2,cpu_coverage:2,partial_inventory:true}}));
   assert.match(await el('private').textContent(),/^≥ 20 MiB$/,'partial memory must not look like a complete total');
   assert.match(await el('working').textContent(),/^≥ 42 MiB$/);assert.match(await el('cpu').textContent(),/≥ 0%/);
   await el('start').click();await el('stop').click();await page.evaluate(()=>answer({sample:{...sample.sample,private_bytes:999*1048576}}));assert.notEqual(await el('private').textContent(),'999 MiB');
   await el('refresh').click();const late=await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').at(-1));
   await page.evaluate(()=>browserUpdate(base));await page.evaluate(()=>browserUpdate(lab));await page.evaluate(late=>performanceLabReply({...sample,...late}),late);assert.equal(await el('private').textContent(),'—');
   assert.equal(await el('history').locator('li').count(),0,'no observations retained across leaving scope');
   assert.equal(await el('refresh').textContent(),lang==='en'?'Measure now':'Измерить сейчас');
   assert(await page.locator('#lab-content').evaluate(e=>e.scrollWidth<=e.clientWidth+1));
   // A toolbar overlay can hide the panel without changing its browser tab.
   await el('refresh').click();const overlayLate=await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').at(-1));
   await page.evaluate(()=>window.openPanel('tools'));assert(await page.locator('#performance-lab').isHidden());
   await page.evaluate(({t})=>performanceLabReply({...sample,...t}),{t:overlayLate});
   assert.equal(await el('history').locator('li').count(),0,'hidden panel must not retain late results');
   await page.evaluate(()=>window.openPanel('performance-lab'));
   assert.equal(await el('private').textContent(),'—');assert(await el('refresh').isEnabled());
   await page.clock.install();await page.evaluate(()=>{const old=window.ipc.postMessage;window.ipc.postMessage=s=>{old(s);const c=JSON.parse(s);if(c.action==='performance_lab_sample')queueMicrotask(()=>answer());};});
   const before=await page.evaluate(()=>sent.length);await el('start').click();for(let i=0;i<12;i++)await page.clock.runFor(1000);
   assert.equal(await page.evaluate(b=>sent.slice(b).filter(x=>x.action==='performance_lab_sample').length,before),5,'single bounded 5-sample session');
   assert.equal(await el('history').locator('li').count(),5);assert(await el('start').isEnabled());
   await el('refresh').click();await page.evaluate(()=>browserUpdate({...lab,current_workspace:8}));assert.equal(await el('private').textContent(),'—','switching workspace clears sample even with same service name');
   await page.evaluate(()=>browserUpdate({...base,private_mode:true}));
   assert(await entry.isHidden(),'no private Settings entry');assert.equal(await el('history').locator('li').count(),0);
   await page.evaluate(()=>{window.ipc.postMessage=s=>sent.push(JSON.parse(s));browserUpdate(lab);});await el('refresh').click();await page.clock.runFor(3600);
   assert.match(await el('status').textContent(),lang==='en'?/No fresh response/:/Нет свежего ответа/);
   assert(await el('refresh').isEnabled());assert.equal(await el('private').textContent(),'—');
   await page.evaluate(()=>browserUpdate({...lab,current_profile:'other'}));assert.equal(await el('status').textContent(),'');
   assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);await page.close();console.log(lang+': entry, scope, controls, real DOM, zero vs N/A, coverage, compare, stale rejection, 5-sample cap, network=0 PASS');
  }
  assert.deepEqual(polishFailures,[],'Lab conservative bounds and focus regressions');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
