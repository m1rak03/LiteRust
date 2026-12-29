'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs');
const {chromium}=require('playwright');

// Same whole-document localization algorithm as the existing Lab suites.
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
function instrumentation(){
  // Count actual APIs in the Linux Chromium renderer; never emulate the DOM.
  const c=window.__probe={numberFormat:0,controls:0,entry:0,lookups:0,listeners:{visibilitychange:0,blur:0,pagehide:0},sent:[]};
  const NumberFormat=Intl.NumberFormat;
  Intl.NumberFormat=new Proxy(NumberFormat,{
    construct(target,args,newTarget){++c.numberFormat;return Reflect.construct(target,args,newTarget);},
    apply(target,self,args){++c.numberFormat;return Reflect.apply(target,self,args);}
  });
  let proto=HTMLElement.prototype;
  while(proto&&!Object.hasOwn(proto,'onclick'))proto=Object.getPrototypeOf(proto);
  const desc=Object.getOwnPropertyDescriptor(proto,'onclick');
  Object.defineProperty(proto,'onclick',{...desc,set(value){
    if(this.id.startsWith('lab-'))++c.controls;
    if(this.id==='open-performance-lab')++c.entry;
    return desc.set.call(this,value);
  }});
  const originalGet=Document.prototype.getElementById;
  Document.prototype.getElementById=function(id){
    if(typeof id==='string'&&id.startsWith('lab-'))++c.lookups;
    return originalGet.call(this,id);
  };
  const add=EventTarget.prototype.addEventListener;
  EventTarget.prototype.addEventListener=function(type,...rest){
    if((this===document&&type==='visibilitychange')||(this===window&&['blur','pagehide'].includes(type)))++c.listeners[type];
    return add.call(this,type,...rest);
  };
  window.ipc={postMessage:s=>c.sent.push(JSON.parse(s))};
  // Fixed wall-clock only for history label comparison, not a native sample.
  const RealDate=Date, stamp=Date.parse('2026-12-29T12:34:56Z');
  window.Date=class extends RealDate{
    constructor(...args){super(...(args.length?args:[stamp]));}
    static now(){return stamp;}
  };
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
  return localize(html,lang).replace('</head>','<script>('+instrumentation.toString()+')();</script></head>');
}
const base={tabs:[{id:25,title:'Ordinary',url:'https://example.invalid/'},{id:26,title:'Lab',url:'literust://performance-lab'}],active:0,live_ids:[25],url:'https://example.invalid/',hidden_tools:[],window_count:1,settings_tab:false,service_panel:null,current_workspace:7,current_profile:'main'};
const settings={...base,active:0,settings_tab:true,service_panel:'settings',url:'literust://settings'};
const lab={...base,active:1,service_panel:'performance-lab',url:'literust://performance-lab'};
const sample={ok:true,environment:{build:'0.23.0',runtime:'158.0.1',platform:'windows'},tabs:{total:6,service:1,loaded:3,unloaded:2},sample:{process_count:4,private_bytes:21034435,working_set_bytes:44103107,memory_coverage:4,cpu_percent:7.06,cpu_coverage:4,partial_inventory:false}};
async function scenario(browser,script,lang,first,expectLazy){
  const page=await browser.newPage({viewport:{width:900,height:780},reducedMotion:'reduce',locale:lang==='en'?'en-US':'ru-RU',timezoneId:lang==='en'?'America/New_York':'Europe/Moscow'});
  const errors=[],requests=[];
  page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>requests.push(r.url()));
  const checkpoints=[],stats=[];
  const capture=async name=>{
    const x=await page.evaluate(()=>({
      counters:{numberFormat:__probe.numberFormat,controls:__probe.controls,entry:__probe.entry,lookups:__probe.lookups,listeners:{...__probe.listeners}},
      snapshot:{
        lab:document.querySelector('#performance-lab').outerHTML,
        entry:document.querySelector('#open-performance-lab').outerHTML,
        address:document.querySelector('#address').value,
        tabs:document.querySelector('#tabs').innerHTML,
        visible:[...document.querySelectorAll('.hub-panel')].filter(e=>!e.hidden).map(e=>e.id),
        focus:document.activeElement?.id||document.activeElement?.className||document.activeElement?.tagName,
        sent:__probe.sent.slice(),
        apis:[typeof window.performanceLabScope,typeof window.performanceLabReply]
      }
    }));
    stats.push({name,...x.counters});checkpoints.push({name,...x.snapshot});return x.counters;
  };
  const state=value=>page.evaluate(value=>browserUpdate(value),value);
  const el=id=>page.locator('#lab-'+id);
  const nativeCount=()=>page.evaluate(()=>__probe.sent.filter(x=>x.action==='performance_lab_sample').length);
  try{
    await page.setContent(toolbar(script,lang));
    const startup=await capture('startup');
    assert.equal(startup.entry,1,'Settings entry remains immediately bound');
    if(expectLazy)assert.equal(startup.controls,0,'No eager Lab controls before Lab entry (got '+startup.controls+')');
    await page.evaluate(()=>{
      performanceLabReply({request:1,workspace:7,tab:26,ok:true});
      performanceLabScope(null);
      window.dispatchEvent(new Event('blur'));
      window.dispatchEvent(new Event('pagehide'));
    });
    const ignored=await capture('previsit-stale');
    if(expectLazy)assert.equal(ignored.controls,0);
    assert.equal(await nativeCount(),0);
    if(first==='via-settings'){
      await state(base);
      await capture('ordinary');
      await state(settings);
      await page.locator('[data-settings-category="performance"]').click();
      await page.locator('#open-performance-lab').click();
      assert.equal(await page.evaluate(()=>__probe.sent.at(-1).action),'show_performance_lab');
      const requested=await capture('entry-request');
      if(expectLazy)assert.equal(requested.controls,0,'No Lab mount on unconfirmed entry IPC');
      assert(await page.locator('#performance-lab').isHidden());
    }else if(first==='private-first'){
      await state({...base,private_mode:true});
      assert(await page.locator('#open-performance-lab').isHidden());
      const closed=await capture('private-first');
      if(expectLazy)assert.equal(closed.controls,0);
      assert.deepEqual(errors,[]);
      assert.deepEqual(requests,[]);
      return {stats,checkpoints};
    }else if(first==='language-snapshot'){
      // Stock native toolbar gets a fixed localized template until restart;
      // test a document.lang mutation too, to preserve the original captured en.
      await page.evaluate(lang=>document.documentElement.lang=lang==='en'?'ru':'en',lang);
    }
    await state(lab);
    const mounted=await capture('first-mounted');
    assert.equal(mounted.controls,7,'All seven Lab controls now installed once');
    assert(await page.locator('#performance-lab').isVisible());
    assert.equal(await nativeCount(),0,'No unsolicited native sampling');
    assert.equal(await el('private').textContent(),'—');
    await el('refresh').focus();await page.keyboard.press('Enter');
    const ticket=await page.evaluate(()=>__probe.sent.filter(x=>x.action==='performance_lab_sample').at(-1));
    assert.deepEqual(ticket,{action:'performance_lab_sample',request:1,workspace:7,tab:26});
    await page.evaluate(({sample,ticket})=>performanceLabReply({...sample,...ticket,request:999}),{sample,ticket});
    assert.equal(await el('history').locator('li').count(),0);
    await page.keyboard.press('Tab');
    assert.equal(await page.evaluate(()=>document.activeElement.id),'lab-stop','native completion has the expected real focused Stop');
    await page.evaluate(({sample,ticket})=>performanceLabReply({...sample,...ticket}),{sample,ticket});
    assert.equal(await el('private').textContent(),lang==='ru'?'20,1 MiB':'20.1 MiB');
    assert.equal(await el('history').locator('li').count(),1);
    await page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>r())));
    assert.equal(await page.evaluate(()=>document.activeElement.id),'lab-refresh','completion restores keyboard focus');
    await capture('sample');
    await el('baseline').click();await el('refresh').click();
    const ticket2=await page.evaluate(()=>__probe.sent.filter(x=>x.action==='performance_lab_sample').at(-1));
    const close=page.locator('#performance-lab .close-panel');
    await close.focus();
    await page.evaluate(({sample,ticket})=>performanceLabReply({...sample,...ticket,sample:{...sample.sample,private_bytes:24*1048576}}),{sample,ticket:ticket2});
    await page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>r())));
    assert(await close.evaluate(e=>e===document.activeElement),'completion must preserve independently focused control');
    await capture('comparison');
    await el('refresh').click();
    const stale=await page.evaluate(()=>__probe.sent.filter(x=>x.action==='performance_lab_sample').at(-1));
    await page.evaluate(()=>window.openPanel('tools'));
    await page.evaluate(({sample,stale})=>performanceLabReply({...sample,...stale}),{sample,stale});
    assert(await page.locator('#performance-lab').isHidden());
    assert.equal(await el('history').locator('li').count(),0);
    await capture('overlay-leave');
    await page.evaluate(()=>window.openPanel('performance-lab'));
    assert(await el('refresh').isEnabled());
    const reopened=await capture('reopen');
    assert.equal(reopened.controls,mounted.controls,'No duplicate binding on reopen');
    assert.deepEqual(reopened.listeners,mounted.listeners,'No duplicate listener on reopen');
    await state({...lab,current_workspace:8});
    await state({...lab,current_profile:'other',current_workspace:8});
    await capture('scope-change');
    await state({...base,private_mode:true});
    assert(await page.locator('#open-performance-lab').isHidden());
    assert.equal(await el('history').locator('li').count(),0);
    await capture('private-exit');
    assert.deepEqual(errors,[]);
    assert.deepEqual(requests,[]);
    return {stats,checkpoints};
  }finally{await page.close();}
}
(async()=>{
  const script=fs.readFileSync(process.env.LITERUST_LAB_SCRIPT||'ui/performance-lab.js','utf8');
  const comparePath=process.env.LITERUST_LAB_COMPARE;
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_CHROMIUM});
  try{
    console.log('Chromium '+browser.version()+' actual toolbar renderer; injected native receipts only');
    for(const lang of ['ru','en'])for(const first of ['via-settings','restored','private-first','language-snapshot']){
      const current=await scenario(browser,script,lang,first,true);
      if(comparePath){
        const old=await scenario(browser,fs.readFileSync(comparePath,'utf8'),lang,first,false);
        for(let i=0;i<current.checkpoints.length;i++){
          const a=current.checkpoints[i],b=old.checkpoints[i];
          for(const key of Object.keys(a)){
            assert.deepEqual(a[key],b[key],lang+'/'+first+'/'+a.name+'/'+key);
          }
        }
        assert.equal(current.checkpoints.length,old.checkpoints.length);
        const before=old.stats[0],after=current.stats[0];
        assert.equal(before.controls-after.controls,7);
        assert.equal(before.numberFormat-after.numberFormat,1);
        assert.equal(before.lookups-after.lookups,7);
        assert.deepEqual(before.listeners,after.listeners,'Original lifecycle listener positions preserved');
        if(first!=='private-first'){
          const m=current.stats.find(x=>x.name==='first-mounted'),o=old.stats.find(x=>x.name==='first-mounted');
          assert.deepEqual(m,o,'Once mounted, total native Intl/lookups/handlers/listeners exactly match');
        }
        console.log(lang+'/'+first+' '+JSON.stringify({before,after,firstMounted:current.stats.find(x=>x.name==='first-mounted')||null})+' exact UI/IPC PASS');
      }else console.log(lang+'/'+first+' lazy entry and lifecycle PASS');
    }
  }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
