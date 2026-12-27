'use strict';
// Component contract tests in real Chromium. The host fixture handles explicit persistence;
// Windows profile storage, native WebView2 and printing are separate integration gates.
const {chromium} = require('playwright');
const assert = require('node:assert/strict'), fs = require('node:fs'), os=require('node:os'), path=require('node:path');
const read = name => fs.existsSync(name) ? fs.readFileSync(name, 'utf8') : ' ';
const blank = {title:'',blocks:[{kind:'paragraph',runs:[]}]};
const fixture = {title:'Заявление',blocks:[
  {kind:'heading1',runs:[{text:'Проверка печати № 71'}]},
  {kind:'paragraph',runs:[{text:'Второй абзац.'}]}
]};
(async()=>{
  const browser=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM ? {executablePath:process.env.LITERUST_CHROMIUM} : {})});
  let n=0, dir;
  const pass = name => console.log('PASS', ++n, name);
  try {
    const p=await browser.newPage({viewport:{width:690,height:720}});
    const errors=[], requests=[];
    p.on('pageerror',e=>errors.push(e.message));
    p.on('request',r=>requests.push(r.url()));
    await p.setContent('<!doctype html><html><meta charset=utf-8><main id="host"></main></html>');
    await p.addScriptTag({content:read('ui/office-editor.js')});
    await p.addStyleTag({content:read('ui/office-editor.css')});
    assert.equal(await p.evaluate(()=>typeof window.LiteRustOfficeEditor?.mount),'function','office editor mount entry point');
    await p.evaluate(()=>{
      window.saves=[];window.previews=[];window.dirty=[];window.bind=lang=>{
        window.editor=LiteRustOfficeEditor.mount(document.getElementById('host'),{language:lang,
          onSave:(doc,ack)=>{saves.push({doc,ack});},onPreview:doc=>{previews.push(doc);},onDirtyChange:v=>dirty.push(v)});
      }; bind('ru');
    });
    const doc=()=>p.evaluate(()=>editor.getDocument()), isDirty=()=>p.evaluate(()=>editor.isDirty());
    const title=p.getByRole('textbox',{name:'Название документа'}), body=p.getByRole('textbox',{name:'Текст документа'});
    const btn=s=>p.getByRole('button',{name:s,exact:true});
    assert.deepEqual(await doc(),blank);assert.equal(await isDirty(),false);
    await title.fill('Заявление');
    await body.click();await p.keyboard.insertText('Проверка печати № 71');
    await p.getByRole('combobox',{name:'Стиль абзаца'}).selectOption('heading1');
    await body.press('End');await body.press('Enter');await p.keyboard.insertText('Второй абзац.');
    assert.deepEqual(await doc(),fixture);assert.equal(await isDirty(),true);
    assert.deepEqual(await p.evaluate(()=>[saves.length,previews.length]),[0,0]);
    pass('Cyrillic title, heading and two blocks through keyboard; no implicit output');
    // Inline formatting must affect only selected text and undo/redo must restore data.
    await body.press('Home');await body.press('Control+Shift+ArrowRight');
    await btn('Полужирный').click();await btn('Курсив').click();await btn('Подчёркивание').click();
    let runs=(await doc()).blocks[1].runs;
    assert.ok(runs[0].text.startsWith('Второй') && runs[0].bold && runs[0].italic && runs[0].underline);
    assert.equal(runs.map(r=>r.text).join(''),'Второй абзац.');assert.equal(runs.at(-1).bold,undefined);
    await btn('Отменить').click();assert.equal((await doc()).blocks[1].runs[0].underline,undefined);
    await btn('Повторить').click();assert.equal((await doc()).blocks[1].runs[0].underline,true);
    pass('selected rich text and bounded undo/redo');
    await btn('Сохранить').click(); const saved=await doc();
    assert.equal(await isDirty(),true); assert.deepEqual(await p.evaluate(()=>saves[0].doc),saved);
    await title.fill('Новый черновик');
    await p.evaluate(()=>saves[0].ack(true));assert.equal(await isDirty(),true);
    assert.equal(await p.evaluate(doc=>editor.setDocument(doc),fixture),false);assert.equal(await title.inputValue(),'Новый черновик');
    await btn('Сохранить').click();await p.evaluate(()=>saves[1].ack(false));assert.equal(await isDirty(),true);
    assert.match(await p.getByRole('status').innerText(),/сохранить/i);
    await btn('Сохранить').click();await p.evaluate(()=>saves[2].ack(true));assert.equal(await isDirty(),false);
    pass('edit during save, failed-write feedback, retry, dirty replacement guard');
    await btn('Предпросмотр').click();assert.deepEqual(await p.evaluate(()=>previews.at(-1)),await doc());
    await p.evaluate(()=>{const restored=saves[2].doc;editor.destroy();bind('en');editor.setDocument(restored);});
    assert.deepEqual(await p.evaluate(()=>editor.getDocument()),await p.evaluate(()=>saves[2].doc));
    assert.equal(await p.getByRole('textbox',{name:'Document title'}).inputValue(),'Новый черновик');
    assert.equal(await isDirty(),false);assert.equal(await p.getByRole('button',{name:'Undo',exact:true}).isDisabled(),true);
    pass('explicit preview uses editor snapshot; EN reopen via host fixture');
    await p.getByRole('textbox',{name:'Document title'}).fill('A');await btn('Save').click();
    await p.evaluate(f=>editor.setDocument(f,{force:true}),fixture);
    await p.getByRole('textbox',{name:'Document title'}).fill('B');await btn('Save').click();
    const safe=await p.evaluate(()=>[saves[3].ack(true),editor.setSaved(),editor.isDirty(),saves[4].ack(true),editor.isDirty()]);
    assert.deepEqual(safe,[false,false,true,true,false]);
    pass('out-of-order reply for a replaced document cannot mark B saved');
    const literal={title:'<b>Literal</b>',blocks:[{kind:'paragraph',runs:[{text:'<em>Text only</em>'}]}]};
    assert.equal(await p.evaluate(d=>editor.setDocument(d),literal),true);
    assert.deepEqual(await doc(),literal);assert.equal(await p.locator('[contenteditable] em').count(),0);
    assert.equal(await p.evaluate(()=>editor.setDocument({title:'bad',blocks:[{kind:'unknown',runs:[]}]})),false);
    assert.deepEqual(await doc(),literal);
    const returned=await p.evaluate(()=>{const d=editor.getDocument();d.blocks[0].runs[0].text='changed';return editor.getDocument();});assert.deepEqual(returned,literal);
    pass('literal text only, malformed model rejected without data loss, detached snapshots');
    await p.getByRole('textbox',{name:'Document body'}).click();
    await p.getByRole('textbox',{name:'Document body'}).press('Control+End');
    await p.evaluate(()=>{const dt=new DataTransfer();dt.setData('text/html','<em>HTML</em>');dt.setData('text/plain',' plain\nline');document.activeElement.dispatchEvent(new ClipboardEvent('paste',{clipboardData:dt,bubbles:true,cancelable:true}));});
    assert.equal((await doc()).blocks.map(b=>b.runs.map(r=>r.text).join('')).join('\n'),'<em>Text only</em> plain\nline');
    assert.equal(await p.locator('[contenteditable] em').count(),0);
    pass('plain multi-line paste, no imported formatting');
    for(const width of [280,390,690,1120]){
      await p.setViewportSize({width,height:720});
      assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true,'no overflow at '+width);
    }
    await p.evaluate(()=>editor.setDocument({title:'Список',blocks:[{kind:'paragraph',runs:[{text:'one'}]}]},{force:true}));
    const enBody=p.getByRole('textbox',{name:'Document body'}), enStyle=p.getByRole('combobox',{name:'Paragraph style'});
    await enBody.click();await enBody.press('End');
    await enStyle.selectOption('bullet');await enBody.press('Enter');await p.keyboard.insertText('two');
    assert.deepEqual((await doc()).blocks.map(b=>b.kind),['bullet','bullet']);
    await enBody.press('Control+a');await enStyle.selectOption('number');
    assert.deepEqual((await doc()).blocks.map(b=>b.kind),['number','number']);
    await enBody.press('Control+End');await enStyle.selectOption('heading2');
    assert.equal((await doc()).blocks[1].kind,'heading2');
    pass('bullets, numbered list and heading 2');
    const enTitle=p.getByRole('textbox',{name:'Document title'});
    await p.evaluate(()=>editor.setDocument({title:'Unicode',blocks:[{kind:'paragraph',runs:[{text:'✓'}]}]},{force:true}));
    await enTitle.fill('Я'.repeat(256));assert.equal((await doc()).title.length,256);
    await enTitle.fill('Я'.repeat(257));assert.equal((await doc()).title.length,256);
    assert.match(await p.getByRole('status').innerText(),/limit/i);
    assert.equal(await p.evaluate(()=>editor.setDocument({title:'x',blocks:Array.from({length:2049},()=>({kind:'paragraph',runs:[]}))},{force:true})),false);
    assert.equal(await p.evaluate(()=>editor.setDocument({title:'x',blocks:[{kind:'paragraph',runs:[{text:'ж'.repeat(262144)}]}]},{force:true})),false);
    assert.equal((await doc()).title.length,256);
    pass('matching UTF-8 title, block and payload limits; failed edits preserve draft');
    await p.evaluate(()=>editor.setDocument({title:'First\r\nLine',blocks:[{kind:'paragraph',runs:[{text:'First'}]}]},{force:true}));
    await enBody.click();await enBody.press('Control+End');await p.keyboard.insertText(' amended');
    assert.equal((await doc()).title,'First\r\nLine','body editing must not silently flatten an imported title');
    pass('editing body preserves imported title data');
    await p.evaluate(d=>editor.setDocument(d,{force:true,unsaved:true}),fixture);
    assert.equal(await isDirty(),true,'freshly imported document is unsaved before typing');
    assert.deepEqual(await doc(),fixture);
    assert.equal(await p.evaluate(d=>editor.setDocument(d),literal),false,'dirty import cannot be replaced accidentally');
    await p.getByRole('textbox',{name:'Document title'}).fill('Edited imported title');
    await btn('Undo').click();assert.deepEqual(await doc(),fixture);
    assert.equal(await isDirty(),true,'undo to import baseline must not mark unpersisted data saved');
    await btn('Save').click();await p.evaluate(()=>saves.at(-1).ack(false));assert.equal(await isDirty(),true);
    await btn('Save').click();await p.evaluate(()=>saves.at(-1).ack(true));assert.equal(await isDirty(),false);
    await p.evaluate(d=>editor.setDocument(d),literal);assert.equal(await isDirty(),false,'ordinary native read defaults clean');
    pass('imported DOCX stays unsaved before typing, across undo and failed Save; ACK cleans');
    await p.evaluate(d=>editor.setDocument(d,{force:true}),literal);
    const before=(await doc());await p.evaluate(()=>editor.destroy());
    assert.equal(await p.locator('#host').textContent(),'');assert.equal(before.title,literal.title);
    assert.deepEqual(requests,[]);assert.deepEqual(errors,[]);
    pass('four responsive widths, cleanup, zero resource requests/errors');
    // A real local JSON round trip driven by the editor Save button, not just
    // setDocument(getDocument()). The host here is a fixture, not the Rust file picker.
    dir=fs.mkdtempSync(path.join(os.tmpdir(),'literust-office-editor-'));
    const file=path.join(dir,'document.json');
    await p.exposeFunction('writeTestDoc',async doc=>{await fs.promises.writeFile(file,JSON.stringify(doc),'utf8');return true;});
    await p.evaluate(f=>{
      window.docKeys=[];document.addEventListener('keydown',e=>{if(e.ctrlKey&&e.key!=='Control')docKeys.push(e.key);});
      window.editor=LiteRustOfficeEditor.mount(document.getElementById('host'),{language:'ru',onSave:d=>writeTestDoc(d),onPreview:d=>previews.push(d)});
      editor.setDocument(f);
    },fixture);
    await title.fill('Заявление № 2');await title.press('Control+s');
    await p.waitForFunction(()=>!editor.isDirty());
    const written=JSON.parse(await fs.promises.readFile(file,'utf8'));
    assert.deepEqual(written,{...fixture,title:'Заявление № 2'});
    const count=await p.evaluate(()=>previews.length);await title.press('Control+p');
    assert.equal(await p.evaluate(()=>previews.length),count+1);
    assert.deepEqual(await p.evaluate(()=>previews.at(-1)),written);
    assert.deepEqual(await p.evaluate(()=>docKeys),[]);
    await p.close();
    const other=await browser.newPage();
    await other.context().setOffline(true);
    await other.setContent('<!doctype html><meta charset=utf-8><div id="fresh"></div>');
    await other.addScriptTag({content:read('ui/office-editor.js')});
    const reopened=await other.evaluate(d=>{
      const fresh=LiteRustOfficeEditor.mount(document.getElementById('fresh'),{language:'ru'});
      if(!fresh.setDocument(d))throw Error('fresh open failed');return fresh.getDocument();
    },JSON.parse(await fs.promises.readFile(file,'utf8')));
    assert.deepEqual(reopened,written);await other.close();
    pass('real local JSON save, tab close, offline new-context reopen; Ctrl+P snapshot not ambient print');
    // Mount through the actual hub, not only the isolated component. Global
    // browser/theme styles must never wash out the two white paper surfaces.
    let hub=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',read('ui/appearance.js'));
    for(const name of ['editor','print','sheets','formats','host'])hub=hub.replace('/* OFFICE_'+name.toUpperCase()+'_SCRIPT */',read('ui/office-'+name+'.js'));
    for(const name of ['editor','sheets'])hub=hub.replace('/* OFFICE_'+name.toUpperCase()+'_CSS */',read('ui/office-'+name+'.css'));
    const integrated=await browser.newPage({viewport:{width:690,height:840}});
    const hubErrors=[];integrated.on('pageerror',e=>hubErrors.push(e.message));
    await integrated.setContent(hub);
    await integrated.evaluate(()=>{
      window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
      window.fixture={tabs:[{id:25,title:'Ordinary'},{id:26,title:'Office'}],active:0,live_ids:[25],url:'https://example.invalid/',print_source:'1:0:25:7:3',hidden_tools:[],window_count:1,settings_tab:false,service_panel:null};
      browserUpdate(fixture);openPanel('tools');
    });
    await integrated.locator('#tool-office').click();
    await integrated.evaluate(()=>browserUpdate({...fixture,active:1,url:'literust://office',service_panel:'office',print_source:null}));
    const revision={session:'0123456789abcdef0123456789abcdef',sequence:0};
    await integrated.evaluate(({doc,revision})=>{
      const req=sent.find(x=>x.action==='office_load');officeReply({request:req.request,ok:true,revision,document:doc});
    },{doc:fixture,revision});
    await integrated.locator('[data-office-action=preview]').click();
    await integrated.evaluate(revision=>{
      const req=sent.find(x=>x.action==='office_prepare');officeReply({request:req.request,ok:true,revision:{...revision,sequence:1}});
    },revision);
    for(const width of [320,690,1120]){
      await integrated.setViewportSize({width,height:840});
      const metrics=await integrated.evaluate(()=>{
        const e=document.querySelector('.office-editor__body'),p=e.querySelector('p'),head=e.querySelector('h1');
        const pp=document.querySelector('#office-preview-page p');const bodyStyle=getComputedStyle(e),pStyle=getComputedStyle(p),previewStyle=getComputedStyle(pp);
        return {editorColor:bodyStyle.color,paragraphColor:pStyle.color,headingColor:getComputedStyle(head).color,paragraphSize:pStyle.fontSize,
          previewColor:previewStyle.color,previewSize:parseFloat(previewStyle.fontSize),
          chosen:Array.from(document.querySelectorAll('#office .office-editor__format button')).map(b=>[b.getBoundingClientRect().width,b.getBoundingClientRect().height]),
          fits:[...document.querySelectorAll('#office-workbench,.office-editor,.office-editor__format,#office-preview-page')].every(e=>e.scrollWidth<=e.clientWidth+1)};
      });
      assert.equal(metrics.editorColor,'rgb(29, 35, 40)');
      assert.equal(metrics.paragraphColor,metrics.editorColor,'editor paragraph must not inherit muted theme foreground');
      assert.equal(metrics.headingColor,metrics.editorColor);
      assert.equal(metrics.paragraphSize,'16px');
      assert.equal(metrics.previewColor,'rgb(23, 23, 23)','preview paragraph must not inherit muted theme foreground');
      assert.ok(Math.abs(metrics.previewSize-11*4/3)<.02);
      assert(metrics.chosen.every(([w,h])=>w>=36&&h>=36));
      assert(metrics.fits);
    }
    assert.deepEqual(hubErrors,[]);await integrated.close();
    pass('real service-page paper styles independent of theme at 320/690/1120');
    console.log(n+'/'+n+' office editor scenarios passed');
  } finally {await browser.close();if(dir){const f=path.join(dir,'document.json');if(fs.existsSync(f))fs.unlinkSync(f);fs.rmdirSync(dir);}}
})().catch(e=>{console.error(e);process.exitCode=1;});
