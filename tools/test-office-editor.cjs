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
    // Chromium delivers the printed Cyrillic character in key, and the
    // physical position in code. Exercise both without changing the host OS.
    const cdp=await p.context().newCDPSession(p);
    async function shortcut(code,key,modifiers=2){
      for(const type of ['rawKeyDown','keyUp'])await cdp.send('Input.dispatchKeyEvent',
        {type,code,key,modifiers,windowsVirtualKeyCode:code.charCodeAt(3)});
    }
    // Rebind to callbacks so this layout check cannot change the file used by the reopen test.
    await p.evaluate(d=>{editor.destroy();bind('ru');editor.setDocument(d);},written);
    await title.fill('Черновик');
    const lengths=()=>p.evaluate(()=>[saves.length,previews.length]);
    const [saveCount,previewCount]=await lengths();
    await shortcut('KeyP','з');await shortcut('KeyS','ы');
    assert.deepEqual(await lengths(),[saveCount+1,previewCount+1],'Ctrl+S/P in a Cyrillic layout');
    assert.deepEqual(await p.evaluate(()=>[saves.at(-1).doc.title,previews.at(-1).title]),['Черновик','Черновик']);
    await p.evaluate(()=>saves.at(-1).ack(true));assert.equal(await isDirty(),false);
    await shortcut('KeyZ','я');assert.equal(await title.inputValue(),written.title);
    await shortcut('KeyY','н');assert.equal(await title.inputValue(),'Черновик');
    await shortcut('KeyZ','я');await shortcut('KeyZ','Я',10);
    assert.equal(await title.inputValue(),'Черновик','Ctrl+Shift+Z in a Cyrillic layout');
    assert.deepEqual(await p.evaluate(()=>docKeys),[],'editor shortcuts do not reach browser commands');
    // Alternate Latin layouts still follow their logical key; Ctrl+Alt must not trigger saving.
    await shortcut('KeyS','o');await shortcut('KeyS','ы',3);
    assert.deepEqual(await lengths(),[saveCount+1,previewCount+1]);
    assert.deepEqual(await p.evaluate(()=>docKeys),['o','ы']);
    await shortcut('KeyO','s');assert.deepEqual(await lengths(),[saveCount+2,previewCount+1]);
    await cdp.detach();
    pass('layout-aware editor save/preview/undo/redo and Latin-layout/AltGr guards');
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
    const rich=await browser.newPage({viewport:{width:690,height:760}});
    const richErrors=[],richRequests=[];rich.on('pageerror',e=>richErrors.push(e.message));rich.on('request',r=>richRequests.push(r.url()));
    await rich.context().setOffline(true);
    await rich.setContent('<!doctype html><meta charset=utf-8><div id="rich"></div>');
    await rich.addScriptTag({content:read('ui/office-editor.js')});
    await rich.addStyleTag({content:read('ui/office-editor.css')});
    await rich.evaluate(d=>{
      window.jobs=[];window.output=[];window.editor=LiteRustOfficeEditor.mount(document.getElementById('rich'),{language:'en',
        onSave(doc,ack){jobs.push({doc,ack});},onPreview(doc){output.push(doc);}});
      editor.setDocument(d);
    },fixture);
    const rdoc=()=>rich.evaluate(()=>editor.getDocument()), dirtyRich=()=>rich.evaluate(()=>editor.isDirty());
    const action=name=>rich.locator('[data-office-action="'+name+'"]');
    const table=()=>rich.locator('[data-office-table]').first();
    const cell=(r,c)=>table().locator('[data-office-cell="'+r+':'+c+'"]');
    await rich.locator('.office-editor__body').click();
    await rich.locator('.office-editor__body').press('Control+Home');
    assert.equal(await action('table').count(),1,'explicit embedded table action missing');
    await action('table').click();
    assert.deepEqual((await rdoc()).blocks.map(b=>b.kind),['heading1','table','paragraph']);
    assert.equal((await rdoc()).blocks[1].rows.length,2);
    assert.equal((await rdoc()).blocks[1].rows[0].length,2);
    assert.equal(await rich.locator('table').count(),1);
    assert.equal(await cell(0,0).evaluate(e=>e===document.activeElement),true);
    await cell(0,0).fill('Товар');
    await cell(0,0).press('Tab');assert.equal(await cell(0,1).evaluate(e=>e===document.activeElement),true);
    await cell(0,1).fill('2');
    await cell(0,1).press('Tab');assert.equal(await cell(1,0).evaluate(e=>e===document.activeElement),true);
    await cell(1,0).fill('<b>Буквальный текст</b>');
    await cell(1,0).press('Control+End');await cell(1,0).press('Enter');await rich.keyboard.insertText('Строка');
    await cell(1,0).press('Shift+Tab');assert.equal(await cell(0,1).evaluate(e=>e===document.activeElement),true);
    await cell(1,1).fill('Итого');
    assert.equal((await rdoc()).blocks[1].rows[1][0].runs.map(r=>r.text).join(''),'<b>Буквальный текст</b>\nСтрока');
    assert.equal(await table().locator('b').count(),0);
    let rows=(await rdoc()).blocks[1].rows;
    assert.equal(rows[0][0].runs[0].text,'Товар');assert.equal(rows[0][1].runs[0].text,'2');assert.equal(rows[1][1].runs[0].text,'Итого');
    assert.deepEqual((await rdoc()).blocks.filter(b=>b.kind!=='table'),fixture.blocks,'unaffected text islands survive data entry');
    pass('embedded 2×2 table, Cyrillic cells, line breaks, literal markup, Tab/Shift+Tab');
    const beforeStructure=await rdoc();
    await table().locator('[data-office-table-action=add-row]').click();
    await table().locator('[data-office-table-action=add-column]').click();
    assert.equal((await rdoc()).blocks[1].rows.length,3);assert.equal((await rdoc()).blocks[1].rows[0].length,3);
    await table().locator('[data-office-table-action=delete-row]').click();
    await table().locator('[data-office-table-action=delete-column]').click();
    assert.deepEqual(await rdoc(),beforeStructure);
    await action('undo').click();assert.equal((await rdoc()).blocks[1].rows[0].length,3);
    await action('redo').click();assert.deepEqual(await rdoc(),beforeStructure);
    // Cell selection cannot delete or mutate adjacent table/paragraph blocks.
    await cell(1,1).press('Control+a');await cell(1,1).press('Backspace');
    assert.equal((await rdoc()).blocks[1].rows[1][1].runs.length,0);
    assert.deepEqual((await rdoc()).blocks.filter(b=>b.kind!=='table'),fixture.blocks);
    await action('undo').click();assert.deepEqual(await rdoc(),beforeStructure);
    pass('structural row/column commands, isolated editable selection and document undo/redo');
    await cell(0,0).press('Control+a');await action('bold').click();
    assert.equal((await rdoc()).blocks[1].rows[0][0].runs[0].bold,true);
    assert.equal(await rich.locator('.office-editor__style').isDisabled(),true);
    await action('undo').click();assert.deepEqual(await rdoc(),beforeStructure);
    // Nonempty row deletion requires an explicit confirmation, not just a click.
    await cell(0,0).click();rich.once('dialog',d=>d.dismiss());
    await table().locator('[data-office-table-action=delete-row]').click();
    assert.deepEqual(await rdoc(),beforeStructure);
    const onlyTable={title:'Only table',blocks:[beforeStructure.blocks[1]]};
    await rich.evaluate(d=>editor.setDocument(d,{force:true}),onlyTable);
    assert.deepEqual(await rdoc(),onlyTable);assert.equal(await rich.locator('[data-office-text]').count(),0);
    await table().locator('[data-office-table-action=before]').click();
    await rich.locator('[data-office-text]').first().fill('Before');
    await table().locator('[data-office-table-action=after]').click();
    await rich.locator('[data-office-text]').last().fill('After');
    const islandDoc=await rdoc();
    assert.deepEqual(islandDoc.blocks,[{kind:'paragraph',runs:[{text:'Before'}]},onlyTable.blocks[0],{kind:'paragraph',runs:[{text:'After'}]}]);
    // Changing the number of text paragraphs before a table reindexes its
    // live segment without stale coordinates when editing that table.
    await rich.locator('[data-office-text]').first().press('Control+End');
    await rich.locator('[data-office-text]').first().press('Enter');
    await rich.keyboard.insertText('Second before');
    await cell(0,1).fill('42');
    assert.deepEqual((await rdoc()).blocks.map(b=>b.kind),['paragraph','paragraph','table','paragraph']);
    assert.equal((await rdoc()).blocks[2].rows[0][1].runs[0].text,'42');
    assert.equal((await rdoc()).blocks[3].runs[0].text,'After');
    pass('rich cell formatting and undo, nonempty deletion cancellation, text insertion around table-only document and reindex');
    // A preexisting block and mixed inline formatting must not be re-encoded
    // merely by edits to another cell or to nearby body text.
    const imported=structuredClone(beforeStructure);
    imported.blocks[1].rows[0][0].runs=[{text:'тов',bold:true,italic:false},{text:'ар',underline:true}];
    imported.blocks[1].rows[0][1].runs=[{text:'',bold:false},{text:'2'}];
    await rich.evaluate(d=>editor.setDocument(d,{force:true}),imported);
    assert.deepEqual(await rdoc(),imported);assert.equal(await dirtyRich(),false);
    assert.equal(await cell(0,0).locator('strong').count(),1);assert.equal(await cell(0,0).locator('u').count(),1);
    await cell(1,1).fill('новая правка');
    await rich.locator('[data-office-text]').last().click();
    await rich.locator('[data-office-text]').last().press('Control+End');await rich.keyboard.insertText(' дополнение');
    assert.deepEqual((await rdoc()).blocks[1].rows[0],imported.blocks[1].rows[0]);
    await action('save').click();const captured=await rdoc();
    await cell(1,1).fill('черновик');await rich.evaluate(()=>jobs.at(-1).ack(true));
    assert.equal(await dirtyRich(),true);assert.deepEqual(await rich.evaluate(()=>jobs.at(-1).doc),captured);
    await action('preview').click();assert.deepEqual(await rich.evaluate(()=>output.at(-1)),await rdoc());
    await action('save').click();await rich.evaluate(()=>jobs.at(-1).ack(false));assert.equal(await dirtyRich(),true);
    await action('save').click();const lastDoc=await rdoc();await rich.evaluate(()=>jobs.at(-1).ack(true));assert.equal(await dirtyRich(),false);
    const tableFile=path.join(dir,'table.json');await fs.promises.writeFile(tableFile,JSON.stringify(lastDoc),'utf8');
    await rich.evaluate(()=>editor.destroy());
    await rich.evaluate(d=>{window.editor=LiteRustOfficeEditor.mount(document.getElementById('rich'),{language:'en'});if(!editor.setDocument(d))throw Error('reopen failed');},JSON.parse(await fs.promises.readFile(tableFile,'utf8')));
    await fs.promises.unlink(tableFile);
    assert.deepEqual(await rdoc(),lastDoc);assert.equal(await cell(1,1).innerText(),'черновик');
    pass('unchanged styled cells exact, edit/save ACK/preview revision snapshots, real file reopen offline');
    const safeRich=await rdoc();
    const bads=[
      {title:'x',blocks:[{kind:'table',rows:[]}]},
      {title:'x',blocks:[{kind:'table',rows:[[{runs:[]}],[{runs:[]},{runs:[]}]]}]},
      {title:'x',blocks:[{kind:'table',rows:[[...Array.from({length:9},()=>({runs:[]}))]]}]},
      {title:'x',blocks:[{kind:'table',rows:Array.from({length:41},()=>[{runs:[]}])}]},
      {title:'x',blocks:[{kind:'table',rows:[[{runs:[{text:'bad',bold:null}]}]]}]},
      {title:'x',blocks:[{kind:'table',rows:[[{runs:[],kind:'paragraph'}]]}]},
      {title:'x',blocks:[{kind:'table',rows:[[{runs:[{text:'bad\0'}]}]]}]},
      {title:'x',blocks:[{kind:'table',rows:[[{runs:[{text:'я'.repeat(262144)}]}]]}]},
      {title:'x',blocks:[{kind:'table',rows:[[{runs:Array.from({length:4097},()=>({text:'x'}))}]]}]},
      {title:'x',blocks:Array.from({length:4},()=>({kind:'table',rows:Array.from({length:40},()=>Array.from({length:8},()=>({runs:[]})))}))}
    ];
    for(const bad of bads){assert.equal(await rich.evaluate(d=>editor.setDocument(d,{force:true}),bad),false);assert.deepEqual(await rdoc(),safeRich);}
    await cell(0,0).evaluate(e=>{const dt=new DataTransfer();dt.setData('text/plain','x'.repeat(512*1024+1));e.dispatchEvent(new ClipboardEvent('paste',{clipboardData:dt,bubbles:true,cancelable:true}));});
    assert.deepEqual(await rdoc(),safeRich,'oversize paste preserves model');
    const exhausted={title:'Runs',blocks:[{kind:'table',rows:[[{runs:Array.from({length:4096},()=>({text:''}))},{runs:[]}]]}]};
    await rich.evaluate(d=>editor.setDocument(d,{force:true}),exhausted);
    await cell(0,1).fill('x');
    assert.deepEqual(await rdoc(),exhausted,'actual cell edit beyond run limit must restore exact document');
    const limit={title:'Limit',blocks:[{kind:'table',rows:Array.from({length:40},()=>Array.from({length:8},()=>({runs:[]})))}]};
    await rich.evaluate(d=>editor.setDocument(d,{force:true}),limit);
    assert.equal(await table().locator('[data-office-table-action=add-row]').isDisabled(),true);
    assert.equal(await table().locator('[data-office-table-action=add-column]').isDisabled(),true);
    for(const width of [280,320,690,1120]){
      await rich.setViewportSize({width,height:760});
      assert.equal(await rich.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
      assert.equal(await table().evaluate(e=>{
        const boxes=Array.from(e.querySelector('tr').querySelectorAll('[data-office-cell]'));
        return boxes.every((b,i)=>!i||boxes[i-1].getBoundingClientRect().right<=b.getBoundingClientRect().left+.5);
      }),true,'narrow table cells must not overlap');
    }
    await rich.evaluate(d=>editor.setDocument(d,{force:true}),safeRich);
    rich.once('dialog',d=>d.dismiss());await table().locator('[data-office-table-action=remove]').click();assert.deepEqual(await rdoc(),safeRich);
    rich.once('dialog',d=>d.accept());await table().locator('[data-office-table-action=remove]').click();
    assert.equal((await rdoc()).blocks.some(b=>b.kind==='table'),false);
    await action('undo').click();assert.deepEqual(await rdoc(),safeRich);
    assert.deepEqual(richErrors,[]);assert.deepEqual(richRequests,[]);
    await rich.close();
    pass('invalid schema/budgets rejected, responsive 8-col table, explicit removal confirmation and undo');
    // Image import uses actual user-selected local PNG bytes and Chromium's
    // bounded decode/canvas, not an embedded example URL or mocked renderer.
    const pic=await browser.newPage({viewport:{width:690,height:760}});
    const picErrors=[],external=[];pic.on('pageerror',e=>picErrors.push(e.message));pic.on('request',r=>{if(/^https?:|^file:/i.test(r.url()))external.push(r.url());});
    await pic.context().setOffline(true);
    await pic.setContent('<!doctype html><meta charset=utf-8><div id="pic"></div>');
    await pic.addScriptTag({content:read('ui/office-editor.js')});await pic.addStyleTag({content:read('ui/office-editor.css')});
    const startPic={title:'Заявление',blocks:[
      {kind:'paragraph',runs:[{text:'Проверка печати № 71'}]},
      {kind:'table',rows:[[{runs:[{text:'Сохранить таблицу',bold:true}]}]]},
      {kind:'paragraph',runs:[{text:'Второй абзац.'}]}
    ]};
    await pic.evaluate(doc=>{
      window.jobs=[];window.output=[];window.editor=LiteRustOfficeEditor.mount(document.getElementById('pic'),{language:'en',
        onSave(doc,ack){jobs.push({doc,ack});},onPreview(doc){output.push(doc);}});
      if(!editor.setDocument(doc))throw Error('initial rich model');
    },startPic);
    const imgDoc=()=>pic.evaluate(()=>editor.getDocument());
    const imgButton=()=>pic.locator('[data-office-action=image]');
    const imgInput=()=>pic.locator('[data-office-image-input]');
    const png=Buffer.from(await pic.evaluate(()=>{
      const c=document.createElement('canvas');c.width=c.height=16;
      const ctx=c.getContext('2d');ctx.fillStyle='#398574';ctx.fillRect(0,0,16,16);
      ctx.fillStyle='#ca8546';ctx.fillRect(2,2,10,10);return c.toDataURL('image/png').split(',')[1];
    }),'base64');
    assert.equal(png.readUInt32BE(16),16);
    await pic.locator('[data-office-text]').first().click();await pic.locator('[data-office-text]').first().press('Control+End');
    assert.equal(await imgButton().count(),1,'explicit local PNG import missing');
    const picker=pic.waitForEvent('filechooser');await imgButton().click();
    await (await picker).setFiles({name:'fixture.png',mimeType:'image/png',buffer:png});
    await pic.waitForFunction(()=>editor.getDocument().blocks.some(b=>b.kind==='image'));
    await pic.waitForFunction(()=>document.querySelector('[data-office-image] img')?.naturalWidth===16);
    const rendered=await imgDoc();assert.deepEqual(rendered.blocks.filter(b=>b.kind!=='image'),startPic.blocks);
    assert.deepEqual(rendered.blocks.map(b=>b.kind),['paragraph','image','table','paragraph']);
    assert.equal(rendered.blocks[1].alt,'');assert.ok(Buffer.from(rendered.blocks[1].png,'base64').length<=128*1024);
    assert.equal(await pic.locator('[data-office-image] img').getAttribute('src'),'data:image/png;base64,'+rendered.blocks[1].png);
    // Use the ordinary copy/paste shortcuts with a synthetic local title.
    // The description is a plain textarea inside the structured editor, not
    // a rich-text editing island. Its native paste must still reach input.
    const imgAlt=pic.getByRole('textbox',{name:'Image description'});
    const copyTitle=pic.getByRole('textbox',{name:'Document title'});
    await copyTitle.press('Control+a');await copyTitle.press('Control+c');
    await imgAlt.press('Control+v');
    assert.equal(await imgAlt.inputValue(),startPic.title,'Ctrl+V pastes into image description');
    assert.deepEqual(await imgDoc(),{...rendered,blocks:rendered.blocks.map((b,i)=>i===1?{...b,alt:startPic.title}:b)});
    assert.equal(await pic.locator('[data-office-image] img').getAttribute('alt'),startPic.title);
    await imgAlt.press('Control+z');assert.deepEqual(await imgDoc(),rendered);
    pass('keyboard paste updates image description and accessible image text; undo restores document');
    await pic.locator('[data-office-image-alt]').fill('Печать предприятия');assert.equal(await pic.locator('[data-office-action=bold]').isDisabled(),true);assert.equal((await imgDoc()).blocks[1].alt,'Печать предприятия');
    await pic.locator('[data-office-action="undo"]').click();assert.equal((await imgDoc()).blocks[1].alt,'');
    await pic.locator('[data-office-action="redo"]').click();assert.equal((await imgDoc()).blocks[1].alt,'Печать предприятия');
    await pic.locator('[data-office-action="preview"]').click();assert.deepEqual(await pic.evaluate(()=>output.at(-1)),await imgDoc());
    await pic.locator('[data-office-action="save"]').click();
    const snap=await imgDoc();await pic.locator('[data-office-image-alt]').fill('Черновик');
    await pic.evaluate(()=>jobs.at(-1).ack(true));assert.equal(await pic.evaluate(()=>editor.isDirty()),true);
    assert.deepEqual(await pic.evaluate(()=>jobs.at(-1).doc),snap);
    await pic.locator('[data-office-action="save"]').click();await pic.evaluate(()=>jobs.at(-1).ack(false));
    assert.equal(await pic.evaluate(()=>editor.isDirty()),true);
    await pic.locator('[data-office-action="save"]').click();await pic.evaluate(()=>jobs.at(-1).ack(true));
    assert.equal(await pic.evaluate(()=>editor.isDirty()),false);
    const savedPic=await imgDoc(),imgFile=path.join(dir,'image.json');
    await fs.promises.writeFile(imgFile,JSON.stringify(savedPic),'utf8');
    await pic.evaluate(()=>editor.destroy());
    await pic.evaluate(d=>{window.editor=LiteRustOfficeEditor.mount(document.getElementById('pic'),{language:'en'});if(!editor.setDocument(d))throw Error('image reopen failed');},JSON.parse(await fs.promises.readFile(imgFile,'utf8')));
    await fs.promises.unlink(imgFile);assert.deepEqual(await imgDoc(),savedPic);
    await pic.waitForFunction(()=>document.querySelector('[data-office-image] img')?.naturalWidth===16);
    pass('explicit local PNG decode/re-encode, image between text/table, alt edit/undo, exact preview, revision-safe save and file reopen offline');
    async function choose(buf,name='bad.png'){
      await imgInput().setInputFiles({name,mimeType:'image/png',buffer:buf});
      await pic.waitForFunction(()=>!document.querySelector('[data-office-action=image]').disabled);
    }
    await choose(Buffer.from('not PNG'));assert.deepEqual(await imgDoc(),savedPic);
    await choose(Buffer.alloc(2*1024*1024+1));assert.deepEqual(await imgDoc(),savedPic);
    const corrupted=Buffer.from(png);corrupted[corrupted.length-1]^=1;
    await choose(corrupted);assert.deepEqual(await imgDoc(),savedPic);
    function chunk(tag,data){
      const buf=Buffer.alloc(12+data.length);buf.writeUInt32BE(data.length);buf.write(tag,4);data.copy(buf,8);
      let crc=0xffffffff;for(const byte of buf.subarray(4,8+data.length)){crc^=byte;for(let k=0;k<8;k++)crc=(crc>>>1)^(0xedb88320&-(crc&1));}
      buf.writeUInt32BE((crc^0xffffffff)>>>0,8+data.length);return buf;
    }
    function addChunk(tag,data){return Buffer.concat([png.subarray(0,33),chunk(tag,data),png.subarray(33)]);}
    await pic.evaluate(()=>{window.bitmapCalls=0;const original=createImageBitmap;window.createImageBitmap=(...args)=>{bitmapCalls++;return original(...args);};});
    // acTL APNG control, complete with a valid chunk CRC, rejected before
    // even calling the media decoder. Static text metadata is stripped.
    const animation=Buffer.alloc(8);animation.writeUInt32BE(1,0);
    await choose(addChunk('acTL',animation));assert.equal(await pic.evaluate(()=>bitmapCalls),0);assert.deepEqual(await imgDoc(),savedPic);
    const hugeDims=Buffer.from(await pic.evaluate(()=>{const c=document.createElement('canvas');c.width=2049;c.height=1;return c.toDataURL('image/png').split(',')[1];}),'base64');
    await choose(hugeDims);assert.equal(await pic.evaluate(()=>bitmapCalls),0);assert.deepEqual(await imgDoc(),savedPic);
    // With valid source framing but damaged compressed payload, only browser
    // decoding can establish the failure. Provide a small CRC-correct stream.
    const framing=[png.subarray(0,8)];for(let pos=8;pos<png.length;){
      const length=png.readUInt32BE(pos),tag=png.toString('ascii',pos+4,pos+8),end=pos+12+length;
      framing.push(tag==='IDAT'?chunk('IDAT',Buffer.from([0x78,0x9c,0,0,0,0,0,0])):png.subarray(pos,end));pos=end;
    }
    await choose(Buffer.concat(framing));assert.equal(await pic.evaluate(()=>bitmapCalls),1);assert.deepEqual(await imgDoc(),savedPic);
    await choose(addChunk('tEXt',Buffer.from('Author\0test personal metadata')));
    const withMetadata=(await imgDoc()).blocks.filter(b=>b.kind==='image').at(-1);
    assert.ok(!Buffer.from(withMetadata.png,'base64').includes(Buffer.from('test personal metadata')));
    await pic.evaluate(d=>editor.setDocument(d,{force:true}),savedPic);
    const malformed=[
      {...savedPic,blocks:[{kind:'image',png:'data:image/png;base64,'+rendered.blocks[1].png,alt:'x'}]},
      {...savedPic,blocks:[{kind:'image',png:corrupted.toString('base64'),alt:'x'}]},
      {...savedPic,blocks:[{kind:'image',png:rendered.blocks[1].png,alt:'я'.repeat(257)}]},
      {...savedPic,blocks:[{kind:'image',png:rendered.blocks[1].png,alt:'bad\0'}]},
      {...savedPic,blocks:[{...rendered.blocks[1],url:'https://example.invalid/'}]},
      {...savedPic,blocks:Array.from({length:5},()=>rendered.blocks[1])}
    ];
    for(const d of malformed){assert.equal(await pic.evaluate(d=>editor.setDocument(d,{force:true}),d),false);assert.deepEqual(await imgDoc(),savedPic);}
    await pic.locator('[data-office-image-alt]').fill('Я'.repeat(257));assert.deepEqual(await imgDoc(),savedPic);
    // Genuine local image decoding input; dimension reduction must be offered,
    // not quietly installed. A broad 1100×4 canvas is within source bounds.
    const large=Buffer.from(await pic.evaluate(()=>{
      const c=document.createElement('canvas');c.width=1100;c.height=4;const ctx=c.getContext('2d');ctx.fillStyle='#d34';ctx.fillRect(0,0,c.width,c.height);
      return c.toDataURL('image/png').split(',')[1];
    }),'base64');
    pic.once('dialog',d=>{assert.match(d.message(),/1100.*1024/);return d.dismiss();});await choose(large);
    assert.deepEqual(await imgDoc(),savedPic);
    pic.once('dialog',d=>{assert.match(d.message(),/1100.*1024/);return d.accept();});await choose(large);
    let largeImage=(await imgDoc()).blocks.filter(b=>b.kind==='image').at(-1);
    assert.equal(Buffer.from(largeImage.png,'base64').readUInt32BE(16),1024);
    for(const width of [280,320,690,1120]){
      await pic.setViewportSize({width,height:760});
      assert.equal(await pic.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
      assert.equal(await pic.locator('[data-office-image]').last().evaluate(e=>e.querySelector('img').getBoundingClientRect().width<=e.clientWidth),true);
    }
    // A complex PNG can be below the source dimension ceiling but above the
    // persisted byte ceiling. The user sees the actual reduced pixel size.
    await pic.evaluate(d=>editor.setDocument(d,{force:true}),savedPic);
    const noisy=Buffer.from(await pic.evaluate(()=>{
      const c=document.createElement('canvas');c.width=c.height=512;const ctx=c.getContext('2d'),
        pixels=ctx.createImageData(512,512);let n=0x42abbc11;
      for(let i=0;i<pixels.data.length;i+=4){
        n^=n<<13;n^=n>>>17;n^=n<<5;pixels.data[i]=n&255;pixels.data[i+1]=(n>>>8)&255;pixels.data[i+2]=(n>>>16)&255;pixels.data[i+3]=255;
      }
      ctx.putImageData(pixels,0,0);return c.toDataURL('image/png').split(',')[1];
    }),'base64');
    assert.ok(noisy.length>128*1024&&noisy.length<=2*1024*1024);
    let proposed=[];
    pic.once('dialog',d=>{proposed=d.message().match(/from 512 × 512 to (\d+) × (\d+)/);assert(proposed&&+proposed[1]<512);return d.dismiss();});await choose(noisy);
    assert.deepEqual(await imgDoc(),savedPic);
    pic.once('dialog',d=>d.accept());await choose(noisy);
    const shrunk=(await imgDoc()).blocks.filter(b=>b.kind==='image').at(-1),outBytes=Buffer.from(shrunk.png,'base64');
    assert.equal(outBytes.readUInt32BE(16),+proposed[1]);assert.equal(outBytes.readUInt32BE(20),+proposed[2]);assert.ok(outBytes.length<=128*1024);
    const copies=Math.floor(256*1024/outBytes.length)+1;
    if(copies<=4){
      assert.equal(await pic.evaluate(d=>editor.setDocument(d,{force:true}),{title:'Too many bytes',blocks:Array.from({length:copies},()=>shrunk)}),false);
    }
    pass('invalid/oversized source, explicit dimensions AND compressed-size reduction, PNG budget and narrow image fit');
    await pic.evaluate(d=>editor.setDocument(d,{force:true}),savedPic);
    // Delay a real file read and edit while it is pending. Old results cannot
    // modify the changed document, or clear the current draft.
    await pic.evaluate(()=>{
      const read=File.prototype.arrayBuffer;
      File.prototype.arrayBuffer=function(){const file=this;return new Promise(resolve=>window.releaseImage=()=>resolve(read.call(file)));};
    });
    await imgInput().setInputFiles({name:'late.png',mimeType:'image/png',buffer:png});
    await pic.waitForFunction(()=>typeof releaseImage==='function');
    await pic.locator('.office-editor__title').fill('Новая правка');
    await pic.evaluate(()=>releaseImage());await pic.waitForFunction(()=>!document.querySelector('[data-office-action=image]').disabled);
    assert.deepEqual(await imgDoc(),{...savedPic,title:'Новая правка'});
    assert.equal(await pic.evaluate(()=>editor.isDirty()),true);
    pic.once('dialog',d=>d.dismiss());await pic.locator('[data-office-image-action=remove]').click();assert.equal((await imgDoc()).blocks.filter(b=>b.kind==='image').length,1);
    pic.once('dialog',d=>d.accept());await pic.locator('[data-office-image-action=remove]').click();assert.equal((await imgDoc()).blocks.filter(b=>b.kind==='image').length,0);
    await pic.locator('[data-office-action=undo]').click();assert.deepEqual(await imgDoc(),{...savedPic,title:'Новая правка'});
    // Again delay the read, but replace the native document. Late completion
    // must not insert into the newly loaded clean document.
    await imgInput().setInputFiles({name:'very-late.png',mimeType:'image/png',buffer:png});
    await pic.evaluate(d=>editor.setDocument(d,{force:true}),startPic);
    await pic.evaluate(()=>releaseImage());await pic.waitForTimeout(80);
    assert.deepEqual(await imgDoc(),startPic);assert.equal(await pic.evaluate(()=>editor.isDirty()),false);
    assert.deepEqual(picErrors,[]);assert.deepEqual(external,[]);await pic.close();
    pass('stale local image read rejected after edit or document replacement; image remove confirmation and undo');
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
