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

(async()=>{
 const browser=await chromium.launch({headless:true, executablePath:process.env.LITERUST_CHROMIUM});
 try {
  console.log('Chromium '+browser.version()+'; actual panel timer lateness (not native input/page FPS); resource replies injected only');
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
   await el('frames').click();await page.waitForFunction(()=>document.getElementById('lab-frame-result').textContent.includes('n=24'));
   console.log(lang+' live renderer / this panel only: '+await el('frame-result').textContent());
   assert.equal(await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').length),0);
   const framesBefore=await el('frame-result').textContent();
   const loop=el('loop-start'),cancelLoop=el('loop-stop'),loopResult=el('loop-result'),loopStatus=el('loop-status');
   assert.equal(await loop.count(),1,'a distinct timer deadline test must have a real control');
   assert.equal(await loop.textContent(),lang==='en'?'Measure timer lateness':'Измерить опоздание таймеров');
   assert.match(await el('loop-explain').textContent(),lang==='en'?/The 50 ms wait is excluded/:/Ожидание 50 мс не входит/);
   assert.match(await el('loop-explain').textContent(),lang==='en'?/not input latency or page FPS/:/не задержка ввода и не FPS сайтов/);
   assert.equal(await loopResult.textContent(),'—');assert(await cancelLoop.isDisabled());
   assert(await loop.evaluate(e=>{const r=e.getBoundingClientRect();return r.left>=0&&r.right<=innerWidth&&r.width>0;}));
   await loop.focus();await page.keyboard.press('Enter');assert(await cancelLoop.evaluate(e=>document.activeElement===e));
   assert(await el('refresh').isDisabled());assert(await el('start').isDisabled());assert(await el('frames').isDisabled());
   await page.waitForFunction(()=>document.querySelector('#lab-loop-result').textContent.includes('n=24'),{},{timeout:6500});
   const real=await loopResult.textContent();assert.match(real,/median [\d.,]+ ms · p95 [\d.,]+ ms · n=24/);
   console.log(lang+' live renderer / timer lateness only: '+real);
   assert.equal(await el('frame-result').textContent(),framesBefore,'measurement does not overwrite the distinct frame metric');
   assert(await loop.evaluate(e=>document.activeElement===e),'focus returns to the local start control on natural completion');
   assert.equal(await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').length),0,'timer-only test does not request native measurements');
   await loop.focus();await page.keyboard.press('Enter');
   await page.keyboard.press('Space');
   assert(await loop.evaluate(e=>document.activeElement===e));assert.equal(await loopResult.textContent(),'—');
   assert.match(await loopStatus.textContent(),lang==='en'?/Stopped/:/Остановлено/);
   await loop.click();await cancelLoop.click();
   assert.equal(await loopResult.textContent(),'—');
   assert(!(await loop.evaluate(e=>document.activeElement===e)),'pointer Stop must not restore keyboard focus');
   await el('refresh').click();assert(await loop.isDisabled());assert(await cancelLoop.isDisabled());
   await page.evaluate(()=>answer());assert(await loop.isEnabled());
   assert.equal(await el('private').textContent(),'20 MiB');
   // Exercise the actual Rust fixture predicates in a fresh English DOM
   // scope with injected resource data, not pretending to run Windows.
   if(lang==='en'){
     await page.evaluate(()=>{browserUpdate(base);browserUpdate(lab);});
     await el('refresh').click();await page.evaluate(()=>answer());
     await el('frames').click();await page.waitForFunction(()=>document.getElementById('lab-frame-result').textContent.includes('n=24'));
     const source=fs.readFileSync('src/navigation_workflow_test.rs','utf8');
     const predicate=label=>{
       const tail=source.split('("'+label+'",wait(T,')[1];
       assert(tail,'missing owned predicate '+label);
       if(tail.startsWith('r#"'))return tail.slice(3,tail.indexOf('"#',3));
       return JSON.parse(tail.match(/^("(?:[^"\\]|\\.)*")/)[1]);
     };
     const idle=predicate('no unsolicited timer measurement'),done=predicate('finish exactly 24 bounded timer callbacks');
     const accepts=code=>page.evaluate(code=>Boolean(eval(code)),code); // test-only read of the actual fixture expression
     assert(await accepts(idle),'idle receipt must be possible in a fresh owned Lab');
     assert(!(await accepts(done)),'idle must not satisfy completion');
     await loop.click();await page.waitForFunction(()=>document.querySelector('#lab-loop-result').textContent.includes('n=24'));
     assert(await accepts(done),'actual timer result must satisfy the fixture expression');
     // Real toolbar DOM reader; memory/CPU values here are deliberately
     // injected test data, not hosted native evidence.
     const read=fs.readFileSync('tools/lab-native-read.js','utf8');
     const readReceipt=()=>page.evaluate(code=>eval(code),read);
     const fields=await readReceipt();
     assert.deepEqual(Object.keys(fields),['private_commit_mib','sum_working_set_mib','cpu_percent','process_count','memory_coverage','cpu_coverage','environment','frame_intervals','timer_lateness']);
     assert.equal(fields.private_commit_mib,'20 MiB');assert.equal(fields.cpu_percent,'0%');
     assert.match(fields.frame_intervals,/n=24$/);assert.match(fields.timer_lateness,/n=24$/);
     const previousMemory=await el('private').textContent();
     await el('private').evaluate(n=>n.textContent='—');
     assert.equal((await readReceipt()).private_commit_mib,null,'current unavailable display is null, not the prior sample');
     await el('private').evaluate((n,v)=>n.textContent=v,previousMemory);
     for(const [id,value] of [
       ['loop-result','median 2 ms · p95 1 ms · n=24'],
       ['loop-result','median 0 ms · p95 5000 ms · n=24'],
       ['loop-result','median 0 ms · p95 0 ms · n=23'],
       ['loop-result','median 0 ms · p95 1,,0 ms · n=24'],
       ['loop-status','Stopped.'],
       ['frame-result','median 123 ms · p95 456 ms · n=24'],
       ['private','999 MiB']
     ]){
       const e=el(id),before=await e.textContent();await e.evaluate((n,v)=>n.textContent=v,value);
       const accepted=await accepts(done);await e.evaluate((n,v)=>n.textContent=v,before);
       assert(!accepted,'strict native fixture refused tampered '+id+' / '+value);
     }
     await page.evaluate(()=>browserUpdate(base));assert.equal(await readReceipt(),null,'retired Lab scope cannot return a receipt');
     await page.evaluate(()=>browserUpdate(lab));
     console.log('Native acceptance predicate: actual DOM, synthetic resource data, seven negative controls PASS');
   }
   const nativeBefore=await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').length);
   await page.clock.install();
   // Freeze the synthetic clock. On-time timer callbacks should report zero,
   // not the requested 50 ms delay. Four purposely late callbacks are enough
   // to move nearest-rank p95 while leaving the median unchanged.
   await page.clock.pauseAt(new Date((await page.evaluate(()=>Date.now()))+50));
   // Only test-side instrumentation of scheduling. Production never patches
   // timers or collects timing data before an explicit measurement.
   await page.evaluate(()=>{
     const originalSet=window.setTimeout,originalClear=window.clearTimeout;
     const pending=new Set();window.probeCounts={scheduled:0,fired:0,peak:0,pending:()=>pending.size};
     window.setTimeout=(fn,delay,...args)=>{
       if(delay!==50)return originalSet(fn,delay,...args);
       ++probeCounts.scheduled;
       const id=originalSet((...values)=>{pending.delete(id);++probeCounts.fired;fn(...values);},delay,...args);
       pending.add(id);probeCounts.peak=Math.max(probeCounts.peak,pending.size);return id;
     };
     window.clearTimeout=id=>{pending.delete(id);return originalClear(id);};
   });
   const counts=()=>page.evaluate(()=>[probeCounts.scheduled,probeCounts.fired,probeCounts.peak,probeCounts.pending()]);
   await page.clock.runFor(5100);assert.deepEqual(await counts(),[0,0,0,0],'opening the panel cannot arm a timer probe');
   await loop.focus();await page.keyboard.press('Enter');
   await page.clock.runFor(1200);
   assert.equal(await loopResult.textContent(),'median 0 ms · p95 0 ms · n=24');
   assert.deepEqual(await counts(),[24,24,1,0],'exactly 24 nonoverlapping callback timers');
   await loop.focus();await page.keyboard.press('Enter');
   await page.clock.runFor(1000);
   for(let i=0;i<4;i++)await page.clock.fastForward(90);
   assert.equal(await loopResult.textContent(),'median 0 ms · p95 40 ms · n=24');
   assert.deepEqual(await counts(),[48,48,1,0],'late callbacks must never lead to catch-up bursts');
   await loop.focus();await page.keyboard.press('Enter');
   await page.clock.runFor(150);await page.keyboard.press('Space');const cancelled=await counts();await page.clock.runFor(5100);
   assert.deepEqual(await counts(),cancelled,'Stop prevents all subsequent timer-probe callbacks');assert.equal(cancelled[3],0);
   assert.equal(await loopResult.textContent(),'—');assert(await loop.isEnabled());
   await loop.focus();await page.keyboard.press('Enter');await page.clock.fastForward(5100);
   assert.equal(await loopResult.textContent(),'—');
   assert.match(await loopStatus.textContent(),lang==='en'?/Not enough timer samples/:/Недостаточно замеров таймеров/);
   await loop.focus();await page.keyboard.press('Enter');await page.clock.runFor(100);
   await el('stop').focus();await page.keyboard.press('Enter');await page.clock.runFor(5100);
   assert.equal(await loopResult.textContent(),'—','global Stop also cancels a pending local probe');
   assert(await loop.isEnabled());assert(await loop.evaluate(e=>document.activeElement===e),'reviewed global keyboard Stop restores its actual timer initiator');
   await loop.focus();await page.keyboard.press('Enter');
   await page.locator('#performance-lab .close-panel').focus();await page.clock.runFor(1200);
   assert.match(await loopResult.textContent(),/n=24$/);
   assert(await page.locator('#performance-lab .close-panel').evaluate(e=>document.activeElement===e),'natural completion must not steal focus from another still-owned control');
   // Each exit path must cancel the outstanding timer and its deadline. The
   // original UI may be reopened immediately, without the retired callback.
   for(const kind of ['overlay','workspace','profile','tab','private','blur','pagehide','visibility']){
     await page.evaluate(()=>window.browserUpdate(lab));
     await loop.focus();await page.keyboard.press('Enter');await page.clock.runFor(100);
     await page.evaluate(kind=>{
       if(kind==='overlay'){window.openPanel('tools');}
       if(kind==='workspace'){browserUpdate({...lab,current_workspace:9});}
       if(kind==='profile'){browserUpdate({...lab,current_profile:'other'});}
       if(kind==='private'){browserUpdate({...base,private_mode:true});}
       if(kind==='tab'){browserUpdate(base);}
       if(kind==='blur'||kind==='pagehide'){window.dispatchEvent(new Event(kind));}
       if(kind==='visibility'){
         Object.defineProperty(document,'hidden',{configurable:true,value:true});
         document.dispatchEvent(new Event('visibilitychange'));
         delete document.hidden;
       }
     },kind);
     const retired=await counts();await page.clock.runFor(5100);
     assert.deepEqual(await counts(),retired,'no retired callbacks after '+kind);assert.equal(retired[3],0);
     assert.equal(await loopResult.textContent(),'—','cancelled '+kind+' cannot report a complete measurement');
     if(kind==='overlay')await page.evaluate(()=>window.openPanel('performance-lab'));
     await page.evaluate(()=>window.browserUpdate(lab));
     assert(await loop.isEnabled());
   }
   assert.equal(await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').length),nativeBefore);
   assert(await page.locator('#lab-content').evaluate(e=>e.scrollWidth<=e.clientWidth+1));
   assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);await page.close();
   console.log(lang+': actual toolbar, 390px, keyboard/Stop, on-time median/p95 0, injected 4×40 ms late p95 40, 8 lifecycle cancellations, bounded timeout, no extra native IPC or network PASS');
  }
  const oldReceipts=['owned foreground and initial model','open Settings in the owned toolbar','select Performance category','open the separate lab tab','no unsolicited memory sampling','explicitly measure real Win32 resource inventory','render complete observed private commit, working set and CPU','sample frame intervals of this toolbar only','finish exactly 24 frame intervals'];
  const addedReceipts=['no unsolicited timer measurement','start timer lateness through the owned toolbar','finish exactly 24 bounded timer callbacks','record bounded observed Lab display values'];
  const workflow=fs.readFileSync('.github/workflows/performance-lab-native-gate.yml','utf8');
  const receipts=[...workflow.matchAll(/'ok: ([^']+)'/g)].map(m=>m[1]);
  assert.deepEqual(receipts,[...oldReceipts,...addedReceipts],'native gate keeps the nine historical receipts and requires all timer receipts');
  const native=fs.readFileSync('src/navigation_workflow_test.rs','utf8').split('"performance-lab"=>p.extend([')[1].split('"queue"|"queue-reopen"')[0];
  let last=-1;
  for(const receipt of [...oldReceipts.slice(1),...addedReceipts]){const i=native.indexOf('("'+receipt+'",');assert(i>last,'ordered native stage '+receipt);last=i;}
  assert.match(workflow,/PASS performance-lab; owned HTTP documents: 0/);
  assert(fs.readFileSync('.github/workflows/windows-build.yml','utf8').includes('node tools/test-performance-lab-timers.cjs'));
  console.log('Native gate source and old twelve plus one required structured receipt: PASS (portable contract, not runtime)');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
