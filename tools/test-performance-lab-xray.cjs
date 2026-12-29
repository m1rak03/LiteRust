'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs');
const { chromium }=require('playwright');
// Production toolbar template substitutions/localization, actual Chromium DOM.
// Only the resource reply envelopes are synthetic; timers and frame callbacks
// below run in this renderer, not on WebView2 or an arbitrary site.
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
function toolbar(lab,lang){
  let html=fs.readFileSync('ui/toolbar.html','utf8');
  const source=fs.readFileSync('src/main.rs','utf8');
  const native=source.slice(source.indexOf('let toolbar_html ='),source.indexOf('startup_trace::phase(StartupPhase::ToolbarCreated)'));
  const substitutions=[...native.matchAll(/\.replace\(\s*"([^"]+)"\s*,\s*include_str!\("\.\.\/ui\/([^"]+)"\)\s*,?\s*\)/g)];
  assert(substitutions.length>=15,'native template substitutions');
  html=html.replace('/* APPEARANCE_SCRIPT */',()=>fs.readFileSync('ui/appearance.js','utf8'));
  for(const [,marker,file] of substitutions){
    assert(html.includes(marker),marker);
    html=html.replace(marker,()=>file==='performance-lab.js'?lab:fs.readFileSync('ui/'+file,'utf8'));
  }
  html=html.replace('{{LITERUST_VERSION}}','0.23.0');
  return localize(html,lang);
}

const base={tabs:[{id:25,title:'Ordinary',url:'https://example.invalid/'},{id:26,title:'Lab',url:'literust://performance-lab'}],active:0,live_ids:[25],url:'https://example.invalid/',hidden_tools:[],window_count:1,settings_tab:false,service_panel:null,current_workspace:7,current_profile:'main'};
const lab={...base,active:1,service_panel:'performance-lab',url:'literust://performance-lab'};
const sample={ok:true,environment:{build:'0.23.0',runtime:'131.0.2903.86',platform:'windows'},tabs:{total:6,service:1,loaded:3,unloaded:2},sample:{process_count:4,private_bytes:20*1048576,working_set_bytes:42*1048576,memory_coverage:4,cpu_percent:0,cpu_coverage:4,partial_inventory:false}};
const keys=['private','working','cpu','mem-coverage','cpu-coverage','frame','timer'];
const sources={private:'private',working:'working',cpu:'cpu','mem-coverage':'mem-coverage','cpu-coverage':'cpu-coverage',frame:'frame-result',timer:'loop-result'};
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_CHROMIUM});
 try{
  console.log('Chromium '+browser.version()+'; actual panel callbacks, synthetic native-resource replies only');
  for(const lang of ['ru','en']){
   const page=await browser.newPage({viewport:{width:390,height:780}});
   const errors=[],requests=[];page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>requests.push(r.url()));
   await page.setContent(toolbar(fs.readFileSync('ui/performance-lab.js','utf8'),lang));
   await page.evaluate(({base,lab,sample})=>{
    Object.assign(window,{base,lab,sample,sent:[]});window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
    window.answer=(x={},override={})=>{const t=sent.filter(y=>y.action==='performance_lab_sample').at(-1);performanceLabReply({...sample,...t,...x,...override});};
    browserUpdate(base);
   },{base,lab,sample});
   const el=id=>page.locator('#lab-'+id),x=id=>el('xray-'+id),nativeCount=()=>page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').length);
   assert.equal(await el('xray').count(),1,'Observed-signals section missing');
   assert(await el('xray').isHidden(),'Lab remains hidden before entry');
   await page.evaluate(()=>browserUpdate(lab));
   const summary=el('xray').locator('summary');
   assert.equal(await summary.textContent(),lang==='en'?'Lag X-ray: observed signals':'Рентген задержек: наблюдаемые сигналы');
   assert.equal(await el('xray').evaluate(e=>e.open),false);
   const beforeExpand=await page.evaluate(()=>sent.length);
   await summary.focus();await page.keyboard.press('Enter');assert.equal(await el('xray').evaluate(e=>e.open),true);
   assert.equal(await nativeCount(),0,'Expanding details is not a measurement');
   assert.equal(await page.evaluate(()=>sent.length),beforeExpand,'Expanding details sends no new IPC');
   assert(await summary.evaluate(e=>e===document.activeElement),'Keyboard detail toggle retains focus');
   if(lang==='en')assert.doesNotMatch(await el('xray').textContent(),/[\u0400-\u04ff]/,'All static English X-ray labels localized');
   const assertUnknown=async()=>{for(const k of keys)assert.equal(await x(k).textContent(),'—',k);};
   const assertMirror=async(...ks)=>{for(const k of ks)assert.equal(await x(k).textContent(),await el(sources[k]).textContent(),k);};
   const cause=()=>el('xray-cause').textContent();
   const unknownCause=lang==='en'?'Cause of the delay: not established.':'Причина задержки: не установлена.';
   await assertUnknown();assert.equal(await cause(),unknownCause);
   // The existing native controls remain the single way to obtain receipts.
   await el('refresh').click();assert.equal(await nativeCount(),1);await page.evaluate(()=>answer());
   await assertMirror(...keys);assert.equal(await x('cpu').textContent(),'0%');assert.equal(await x('private').textContent(),'20 MiB');
   assert.equal(await cause(),unknownCause);
   await el('refresh').click();await page.evaluate(()=>answer({sample:{...sample.sample,memory_coverage:2,cpu_coverage:2,partial_inventory:true,private_bytes:21*1048576,working_set_bytes:null,cpu_percent:17.1}}));
   await assertMirror(...keys);assert.equal(await x('private').textContent(),'≥ 21 MiB');assert.equal(await x('working').textContent(),'—');assert.match(await x('cpu').textContent(),/^≥ 17/);assert.match(await x('mem-coverage').textContent(),/^2\/4/);
   await el('refresh').click();await page.evaluate(()=>answer({sample:{...sample.sample,process_count:null,memory_coverage:0,cpu_coverage:0,private_bytes:100,working_set_bytes:0,cpu_percent:0,partial_inventory:true}}));
   await assertMirror(...keys);for(const k of ['private','working','cpu'])assert.equal(await x(k).textContent(),'—','zero coverage not a measurement');assert.equal(await cause(),unknownCause);
   await el('refresh').click();await page.evaluate(()=>answer({ok:false}));await assertUnknown();
   await el('refresh').click();await page.evaluate(()=>answer());
   const beforeLocal=await nativeCount();await el('frames').click();
   await page.waitForFunction(()=>document.getElementById('lab-frame-result').textContent.includes('n=24'));
   await assertMirror('frame');assert.match(await x('frame').textContent(),/n=24$/);
   await el('loop-start').click();await page.waitForFunction(()=>document.getElementById('lab-loop-result').textContent.includes('n=24'));
   await assertMirror('frame','timer');assert.match(await x('timer').textContent(),/n=24$/);
   assert.equal(await nativeCount(),beforeLocal,'Local observed timing never adds native IPC');
   assert.equal(await cause(),unknownCause);
   // A rerun canceled before completion must not repeat the older result.
   await el('loop-start').click();await el('loop-stop').click();assert.equal(await x('timer').textContent(),'—');
   await el('frames').click();await el('stop').click();assert.equal(await x('frame').textContent(),'—');
   await el('refresh').click();const stale=await page.evaluate(()=>sent.filter(y=>y.action==='performance_lab_sample').at(-1));
   await page.evaluate(()=>{browserUpdate({...lab,current_workspace:8});browserUpdate(lab);});
   await page.evaluate(t=>performanceLabReply({...sample,...t}),stale);
   await assertUnknown();assert.equal(await cause(),unknownCause);
   await page.evaluate(()=>browserUpdate({...base,private_mode:true}));assert(await el('xray').isHidden());await page.evaluate(()=>browserUpdate(lab));await assertUnknown();
   await page.clock.install();
   await el('refresh').click();await page.evaluate(()=>answer());
   await el('refresh').click();await page.clock.runFor(3600);
   await assertUnknown();assert.equal(await cause(),unknownCause);
   for(const w of [320,390,690,1120]){
    await page.setViewportSize({width:w,height:780});
    if(!await el('xray').evaluate(e=>e.open))await summary.click();
    assert(await el('xray').evaluate(e=>e.scrollWidth<=e.clientWidth+1),'No X-ray horizontal overflow at '+w);
   }
   assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);
   await page.close();console.log(lang+': exact source labels/unknown/partial/zero/scope/controls, 4 widths, no new IPC/network PASS');
  }
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
