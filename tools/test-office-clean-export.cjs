'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const root=path.resolve(__dirname,'..'),sourcePath=path.join(root,'ui','office-clean-export.js');
const imagePng='aW1hZ2U='; // opaque local fixture: clean text export must never decode/copy image bytes.
const doc={title:'Отчёт',blocks:[
  {kind:'heading1',runs:[{text:'Контакты',bold:true}]},
  {kind:'paragraph',runs:[{text:'Почта admin@example.test, телефон +7 (999) 123-45-67. LOCAL-MANUAL.'}]},
  {kind:'table',rows:[[{runs:[{text:'api_key=alpha123'}]},{runs:[{text:'https://example.invalid/page?token=qwerty&lang=ru'}]}]]},
  {kind:'paragraph',runs:[{text:'Authorization: Bearer secretABC'}]},
  {kind:'image',png:imagePng,alt:'ALT photo@hidden.test'},
  {kind:'number',runs:[{text:'Первый'}]},{kind:'number',runs:[{text:'Второй'}]}
]};
(async()=>{
  assert(fs.existsSync(sourcePath),'Missing clean export module');
  const source=fs.readFileSync(sourcePath,'utf8'),style=fs.readFileSync(path.join(root,'ui/office-clean-export.css'),'utf8');
  const window={};vm.runInNewContext(source,{window,TextEncoder});
  const api=window.LiteRustOfficeCleanExport,normalize=v=>JSON.parse(JSON.stringify(v));
  assert(api&&typeof api.mount==='function');
  const frozen=JSON.stringify(doc);
  const plain=api.flattenDocument(doc),withAlt=api.flattenDocument(doc,{includeImageAlt:true,language:'en'});
  assert.match(plain,/^Отчёт\n\nКонтакты/);assert.match(plain,/api_key=alpha123\thttps:/);assert.match(plain,/1\. Первый\n2\. Второй/);
  assert.doesNotMatch(plain,/ALT|photo@|aW1hZ2U=/);assert.match(withAlt,/ALT photo@hidden\.test/);
  const result=normalize(api.suggest(plain));
  const values=result.ranges.map(r=>[plain.slice(r.start,r.end),r.kinds]);
  for(const [v,k] of [['admin@example.test','email'],['+7 (999) 123-45-67','phone'],['alpha123','secret'],['qwerty','query'],['ru','query'],['secretABC','secret']]){
    const item=values.find(([text,kinds])=>text===v&&kinds.includes(k));assert(item,JSON.stringify(values));
  }
  assert.equal(result.limited,false);for(let i=1;i<result.ranges.length;i++)assert(result.ranges[i-1].end<=result.ranges[i].start);
  const secret='a'.repeat(5000),long='token='+secret+'\n';
  assert.equal(api.redact(long,api.suggest(long).ranges),'token=[REDACTED]\n','long value cannot be partially masked');
  const overlap='https://example.invalid/?token=user@example.test';
  const o=api.suggest(overlap).ranges;assert.equal(o.length,1);assert.equal(api.redact(overlap,o),'https://example.invalid/?token=[REDACTED]');
  assert.equal(api.suggest(api.redact(overlap,o)).ranges.length,0);
  assert(api.suggest(Array.from({length:500},(_,i)=>'a'+i+'@a.test').join(' ')).limited);
  const storm='token='.repeat(80000)+'end';assert.equal(api.redact(storm,api.suggest(storm).ranges),'token=[REDACTED]');
  assert.equal(api.suggest('https://a.test '.repeat(20000)).ranges.length,0);
  assert.equal(api.suggest('https://example.invalid/#section?value=x').ranges.length,0);
  assert.throws(()=>api.suggest('Я'.repeat(256*1024+1)));
  assert.throws(()=>api.suggest('bad\0text'));assert.throws(()=>api.suggest('\ud800'));
  for(const malformed of [{}, {...doc,blocks:[{kind:'foreign',runs:[]}]},{...doc,blocks:[{kind:'table',rows:[[ {runs:[]} ],[]]}]}, {...doc,blocks:[{kind:'paragraph',runs:[{text:'x',href:'remote'}]}]}, {...doc,title:'Я'.repeat(257)}])
    assert.throws(()=>api.flattenDocument(malformed));
  assert.throws(()=>api.redact('abc',[{start:0,end:2},{start:1,end:3}]));
  assert.throws(()=>api.redact('😸',[{start:1,end:2}]));
  assert.equal(JSON.stringify(doc),frozen);
  console.log('PASS bounded typed flatten, privacy-safe image exclusion, heuristic ranges, long/overlap/bounds, original unchanged');
  const {chromium}=require('playwright');
  const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_PATH?{executablePath:process.env.CHROMIUM_PATH}:{})});
  try{
    const context=await browser.newContext({offline:true}),page=await context.newPage({viewport:{width:320,height:800}});
    const requests=[],errors=[];page.on('request',r=>requests.push(r.url()));page.on('pageerror',e=>errors.push(e.message));
    await page.setContent('<main id="host"></main><style>'+style+'</style>');await page.addScriptTag({content:source});
    await page.evaluate(doc=>{
      window.original=doc;window.before=JSON.stringify(doc);window.exports=[];window.cancels=0;window.release=null;window.clipboardWrites=0;
      Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:()=>{window.clipboardWrites++}}});
      window.handle=window.LiteRustOfficeCleanExport.mount(document.getElementById('host'),{
        language:'en',document:doc,onExport:text=>{window.exports.push(text);return new Promise((resolve,reject)=>{window.release=resolve;window.rejectSave=reject})},
        onCancel:()=>window.cancels++
      });
    },doc);
    const output=page.locator('[data-clean-export="text"]'),exportBtn=page.locator('[data-clean-export="export"]');
    assert.equal(await output.inputValue(),plain);
    await page.locator('[data-clean-export="include-alt"]').check();assert.match(await output.inputValue(),/photo@hidden.test/);
    await page.locator('[data-clean-export="include-alt"]').uncheck();assert.doesNotMatch(await output.inputValue(),/photo@hidden.test/);
    assert(await exportBtn.isDisabled());
    const email=page.locator('[data-clean-kind="email"]').first();await email.locator('input').check();
    await page.locator('[data-clean-export="apply"]').click();
    let edited=await output.inputValue();assert(!edited.includes('admin@example.test'));assert(edited.includes('+7 (999) 123-45-67'));
    assert(edited.includes('[REDACTED]'));
    page.once('dialog',dialog=>dialog.dismiss());await page.locator('[data-clean-export="include-alt"]').click();
    assert.equal(await output.inputValue(),edited);assert(!(await page.locator('[data-clean-export="include-alt"]').isChecked()));
    await output.evaluate(el=>{const start=el.value.indexOf('LOCAL-MANUAL');el.focus();el.setSelectionRange(start,start+'LOCAL-MANUAL'.length)});
    await page.locator('[data-clean-export="manual"]').click();edited=await output.inputValue();
    assert(!edited.includes('LOCAL-MANUAL'));
    const reviewed=page.locator('[data-clean-export="review"]');await reviewed.check();assert(!(await exportBtn.isDisabled()));
    edited+='\nUser edited final copy';await output.fill(edited);assert(await exportBtn.isDisabled());assert(!(await reviewed.isChecked()));
    assert(await reviewed.isDisabled());await page.locator('[data-clean-export="refresh"]').click();
    await reviewed.check();assert.equal(await page.evaluate(()=>window.exports.length),0);
    await output.evaluate(el=>{el.value+=' stale'});
    await exportBtn.click();assert.equal(await page.evaluate(()=>window.exports.length),0);assert(await exportBtn.isDisabled());
    await output.fill(edited);await page.locator('[data-clean-export="refresh"]').click();await reviewed.check();
    await exportBtn.click();assert(await exportBtn.isDisabled());assert(await output.isDisabled());
    assert.deepEqual(await page.evaluate(()=>window.exports),[edited]);
    await exportBtn.evaluate(b=>b.click());assert.equal(await page.evaluate(()=>window.exports.length),1);
    assert(await page.locator('[data-clean-export="cancel"]').isDisabled());
    await page.evaluate(()=>window.release(false));
    await page.waitForFunction(()=>!document.querySelector('[data-clean-export="export"]').disabled);
    assert.equal(await output.inputValue(),edited);assert.match(await page.locator('[data-clean-export="status"]').innerText(),/not saved|cancel/i);
    await exportBtn.click();await page.evaluate(()=>window.rejectSave(Error('test failure')));
    await page.waitForFunction(()=>!document.querySelector('[data-clean-export="export"]').disabled);
    assert.equal(await output.inputValue(),edited);assert.match(await page.locator('[data-clean-export="status"]').innerText(),/Unable to save/);
    await exportBtn.click();await page.evaluate(()=>window.release(true));
    await page.waitForFunction(()=>document.querySelector('[data-clean-export="status"]').textContent.includes('saved'));
    assert.deepEqual(await page.evaluate(()=>window.exports),[edited,edited,edited]);assert.equal(await page.evaluate(()=>window.clipboardWrites),0);assert.equal(await page.evaluate(()=>JSON.stringify(window.original)),frozen);assert.equal(await page.evaluate(()=>window.handle.isDirty()),false);
    await page.locator('[data-clean-export="cancel"]').click();assert.equal(await page.evaluate(()=>window.cancels),1);
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
    await page.evaluate(()=>{window.handle.destroy();window.handle=window.LiteRustOfficeCleanExport.mount(document.getElementById('host'),{language:'ru',text:'Текст test@sample.test',onExport:()=>false,onCancel:()=>{}})});
    assert.match(await page.locator('.lr-clean-export').innerText(),/могут ошибаться и пропускать данные/i);
    assert.equal(await page.locator('[data-clean-export="include-alt"]').count(),0);
    await page.locator('[data-clean-export="text"]').fill('Я'.repeat(256*1024+1));
    assert(await page.locator('[data-clean-export="export"]').isDisabled());
    assert.match(await page.locator('[data-clean-export="status"]').innerText(),/размер|лимит/i);
    await page.evaluate(()=>window.handle.destroy());assert.equal(await page.locator('.lr-clean-export').count(),0);
    // A late native completion after destroy must not alter another preview.
    await page.evaluate(()=>{window.handle=window.LiteRustOfficeCleanExport.mount(document.getElementById('host'),{language:'en',text:'copy',onExport:()=>new Promise(resolve=>window.late=resolve)})});
    await page.locator('[data-clean-export="review"]').check();await page.locator('[data-clean-export="export"]').click();
    assert.equal(await page.evaluate(()=>window.handle.isPending()),true);
    await page.evaluate(()=>{window.handle.destroy();window.late(true);});
    assert.equal(await page.locator('.lr-clean-export').count(),0);
    assert.deepEqual(requests,[]);assert.deepEqual(errors,[]);
    console.log('PASS actual Chromium: optional alt, explicit selected/manual redactions, review, edit, await/cancel/retry native ack, original unchanged, RU/EN, 320px, no network');
  }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
