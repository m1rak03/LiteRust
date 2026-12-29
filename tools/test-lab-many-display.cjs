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
  const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_CHROMIUM});
  try{
    const page=await browser.newPage({viewport:{width:900,height:640}});
    const requests=[],errors=[];page.on('request',r=>requests.push(r.url()));page.on('pageerror',e=>errors.push(e.message));
    let html=fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
    html=html.replace('/* PERFORMANCE_LAB_SCRIPT */',()=>fs.readFileSync('ui/performance-lab.js','utf8'));
    await page.setContent(localize(html,'en'));
    await page.evaluate(()=>{
      window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
      const tabs=Array.from({length:24},(_,i)=>({id:i+1,title:i===23?'Lab':'Home'}));
      window.lab={tabs,active:23,live_ids:tabs.slice(0,23).map(t=>t.id),url:'literust://performance-lab',hidden_tools:[],window_count:1,settings_tab:false,service_panel:'performance-lab',current_workspace:0,current_profile:'main'};
      browserUpdate(lab);
      window.sample={ok:true,environment:{build:'0.22.0',runtime:'131.0.2903.86',platform:'windows'},tabs:{total:24,service:1,loaded:23,unloaded:0},sample:{process_count:4,private_bytes:1234*1048576+524288,working_set_bytes:2345*1048576+629146,memory_coverage:4,cpu_percent:7.1,cpu_coverage:4,partial_inventory:false}};
      window.reply=(x={})=>performanceLabReply({...sample,...sent.filter(y=>y.action==='performance_lab_sample').at(-1),...x});
    });
    const script=fs.readFileSync('tools/lab-many-native-read.js','utf8');
    const read=(id=24)=>page.evaluate(({script,id})=>eval('('+script+')('+id+')'),{script,id});
    assert.equal(await read(),null,'idle is not a complete receipt');
    assert.equal(await page.evaluate(()=>sent.filter(x=>x.action==='performance_lab_sample').length),0);
    await page.locator('#lab-refresh').click();
    await page.evaluate(()=>reply());
    assert.deepEqual(await read(),{private_commit_mib:'1,234.5 MiB',sum_working_set_mib:'2,345.6 MiB',cpu_percent:'7.1%',process_count:'4',
        memory_coverage:'4/4',cpu_coverage:'4/4',environment:'LiteRust 0.22.0 · WebView2 131.0.2903.86 · windows',frame_intervals:'—',timer_lateness:'—'});
    assert.equal(await read(23),null,'wrong logical owner');
    await page.evaluate(()=>document.getElementById('lab-loaded').textContent='24');
    assert.equal(await read(),null,'parked page cannot inflate current loaded count');
    await page.evaluate(()=>document.getElementById('lab-loaded').textContent='23');
    await page.evaluate(()=>document.getElementById('lab-history').append(document.createElement('li')));
    assert.equal(await read(),null,'extra history row rejected');
    await page.evaluate(()=>document.getElementById('lab-history').lastChild.remove());
    await page.evaluate(()=>document.getElementById('lab-frame-result').textContent='median 16.7 ms · p95 16.7 ms · n=24');
    assert.equal(await read(),null,'unrequested frame probe rejected');
    await page.evaluate(()=>{browserUpdate({...lab,current_workspace:7});browserUpdate(lab);});
    assert.equal(await read(),null,'scope change cannot retain old receipt');
    await page.locator('#lab-refresh').click();
    await page.evaluate(()=>reply({sample:{...sample.sample,partial_inventory:true,memory_coverage:3,cpu_coverage:3}}));
    assert.equal(await read(),null,'partial native-shaped reply does not satisfy complete receipt');
    assert.equal(await page.evaluate(()=>sent.filter(x=>x.action==='performance_lab_sample').length),2);
    assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);
    console.log('Chromium '+browser.version()+': actual EN toolbar, one synthetic complete display, six negative controls, no network; not native measurements');
    await page.close();
  }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
