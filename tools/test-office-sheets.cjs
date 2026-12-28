'use strict';
// Run from repository root. --unit runs without a browser dependency.
const assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path');
assert.ok(fs.existsSync('ui/office-sheets.js'), 'Office sheets module is missing');
const S = require('../ui/office-sheets.js');
const text = v => ({kind:'text',value:v}), number = v => ({kind:'number',value:String(v)}), formula = v=>({kind:'formula',value:'='+v});
const saved = {version:1,rows:[[text('Деталь'),number(7),number(8)],[text('Итого'),formula('SUM(B1:C1)'),formula('AVERAGE(B1:C1)')]]};
let passed=0;
function test(name,f){f();++passed;console.log('PASS',name)}
test('2×3 Cyrillic save/read serialization retains formulas and values',()=>{
  const cloned=S.validateSheet(JSON.parse(JSON.stringify(saved))); assert.deepEqual(cloned,saved);
  cloned.rows[0][0].value='Другой'; assert.equal(saved.rows[0][0].value,'Деталь');
  assert.deepEqual(S.calculate(saved),[['Деталь',7,8],['Итого',15,7.5]]);
});
test('precedence, nested functions, decimal values, unary, ranges',()=>{
 const s=S.importCSV('4,3,=2*-3+4/(2+2)\r\n6,9,"=AVERAGE(SUM(A1:B1),A2,B2)"',{allowFormulas:true});
 assert.deepEqual(S.calculate(s),[[4,3,-5],[6,9,22/3]]);
});
test('cycles/cell bounds/bad input/errors propagate, corrected edit recalculates',()=>{
 const a=S.importCSV('=B1,=A1,=1/0,=A8,=NOPE(1),=2+,=C1+1',{allowFormulas:true});
 assert.deepEqual(S.calculate(a)[0],['#CYCLE!','#CYCLE!','#DIV/0!','#REF!','#NAME?','#FORMULA!','#DIV/0!']);
 a.rows[0][1]=number(10);assert.equal(S.calculate(a)[0][0],10);
});
test('inert formula-like imports; exported text is neutralized, formulas output as values',()=>{
 const a=S.importCSV('=1+2,+3,@SUM(A1),-7');
 assert.deepEqual(a.rows[0],[text('=1+2'),text('+3'),text('@SUM(A1)'),number(-7)]);
 const b=S.exportCSV(a);assert.equal(b.text,"'=1+2,'+3,'@SUM(A1),-7");assert.equal(b.neutralized,3);
 assert.equal(S.exportCSV(saved).text,'Деталь,7,8\r\nИтого,15,7.5');
 assert.equal(S.calculate(S.importCSV('=1+2',{allowFormulas:true}))[0][0],3);
});
test('RFC4180 commas, doubled quotes, embedded CRLF, Unicode BOM, significant zeroes',()=>{
 const csv='\ufeff"Сыр, 42","Кавычка ""и""\r\nстрока",0017\r\n,,\r\n';
 const s=S.importCSV(csv);assert.equal(s.rows.length,2);assert.equal(s.rows[0][1].value,'Кавычка "и"\r\nстрока');
 assert.equal(s.rows[0][2].kind,'text');assert.deepEqual(S.importCSV(S.exportCSV(s).text),s);
});
test('bounded strict data model, CSV, parser depth and unrecoverable unsafe edits',()=>{
 for(const x of ['"bad','"ok"x','x"y','a'.repeat(4097),'a,'.repeat(32)])assert.throws(()=>S.importCSV(x));
 for(const x of [-1,0,129,1.5])assert.throws(()=>S.createSheet(x,1));
 assert.throws(()=>S.validateSheet({version:1,rows:[[formula('1')],[]]}));
 assert.throws(()=>S.validateSheet({version:1,rows:[[{kind:'number',value:'NaN'}]]}));
 const deep=S.importCSV('='+ '('.repeat(150)+'1'+')'.repeat(150),{allowFormulas:true});
 assert.equal(S.calculate(deep)[0][0],'#LIMIT!');
});
test('aggregates skip text/blanks, scalar coercion is explicit; typed formulas local only',()=>{
 const s=S.importCSV('a,,0,=A1+1,=SUM(A1:B1),=AVERAGE(A1:B1),=B1+2',{allowFormulas:true});
 assert.deepEqual(S.calculate(s)[0],['a','',0,'#VALUE!',0,'#DIV/0!',2]);
 const bad=S.importCSV('=SOMETHING.REMOTE(A1)',{allowFormulas:true});assert.match(S.calculate(bad)[0][0],/^#/);
});
test('CSV export shields leading controls/space ignoring harmless numeric cells',()=>{
 const s={version:1,rows:[[text('  =1+4'),text('\t=5'),text('-7'),number(-7)]]};
 assert.equal(S.exportCSV(s).neutralized,3);
});
test('locale formula-like text remains inert in exported CSV',()=>{
 const s={version:1,rows:[['＝1+1','＋2','－3','＠x'].map(text)]};assert.equal(S.exportCSV(s).neutralized,4);
});
test('bounded reference depth must not poison independently evaluable neighbours',()=>{
 const s=S.createSheet(70,1);for(let i=0;i<69;i++)s.rows[i][0]=formula('A'+(i+2));s.rows[69][0]=number(7);
 const v=S.calculate(s);assert.equal(v[0][0],'#LIMIT!');assert.equal(v[62][0],7);
});
test('CSV export refuses amplified output rather than constructing an oversized download',()=>{
 const s=S.createSheet(32,26);s.rows[0][0]=text('x'.repeat(2048));
 for(let r=0;r<32;r++)for(let c=0;c<26;c++)if(r||c)s.rows[r][c]=formula('A1');
 assert.throws(()=>S.exportCSV(s),/bounds/);
});
test('long identifier is never silently rounded into a different integer',()=>{
 const s=S.importCSV('9007199254740993,9007199254740991');assert.deepEqual(s.rows[0],[text('9007199254740993'),number('9007199254740991')]);
 assert.deepEqual(S.calculate(s)[0],['9007199254740993',9007199254740991]);
});
const evidence={text:'=SUM(A1:B1)\r\n<img src="https://example.invalid/image">  ',url:'https://example.org/page?q=%D1%82#part',date:'2026-12-27T16:00:00.123Z'};
test('evidence appends literal exact quote, source and date; occupied cells stay intact',()=>{
 const old={version:1,rows:[[text('Материал'),number(7),formula('B1+1'),text('D'),text('E')]]};
 const before=JSON.stringify(old),next=S.appendEvidence(old,evidence);
 assert.equal(JSON.stringify(old),before);assert.notEqual(next,old);assert.deepEqual(next.rows[0],old.rows[0]);
 assert.deepEqual(next.rows[1],[text(evidence.text),text(evidence.url),text(evidence.date),text(''),text('')]);
 assert.deepEqual(S.calculate(next)[1],[evidence.text,evidence.url,evidence.date,'','']);
 assert.equal(S.appendEvidence(old,{...evidence,text:'  '+evidence.text}).rows[1][0].value,'  '+evidence.text);
});
test('evidence safely extends narrow sheets and refuses overflow without mutation',()=>{
 const narrow={version:1,rows:[[text('Keep')],[number(42)]]};
 const added=S.appendEvidence(narrow,evidence);assert.deepEqual(added.rows,[[text('Keep'),text(''),text('')],[number(42),text(''),text('')],[text(evidence.text),text(evidence.url),text(evidence.date)]]);
 const full=S.createSheet(S.LIMIT.rows,3),before=JSON.stringify(full);
 assert.throws(()=>S.appendEvidence(full,evidence),/bounds/);assert.equal(JSON.stringify(full),before);
 const byteFull=S.createSheet(6,26);let n=128;for(const row of byteFull.rows)for(const cell of row)if(n-->0)cell.value='X'.repeat(2048);
 assert.doesNotThrow(()=>S.validateSheet(byteFull));const old=JSON.stringify(byteFull);assert.throws(()=>S.appendEvidence(byteFull,evidence),/bounds/);assert.equal(JSON.stringify(byteFull),old);
 const maximum={text:'Я'.repeat(S.LIMIT.cell),url:'https://x.example/',date:'2026-12-27'};
 assert.equal(S.appendEvidence(narrow,maximum).rows[2][0].value,maximum.text);
 assert.throws(()=>S.appendEvidence(narrow,{...maximum,text:maximum.text+'x'}));assert.deepEqual(narrow.rows,[[text('Keep')],[number(42)]]);
});
test('evidence accepts valid web source and calendar dates, rejects malformed metadata',()=>{
 const sh=S.createSheet(1,1);
 for(const bad of ['', '  \r\n', 'a\0b', 'bad\ud800'])assert.throws(()=>S.appendEvidence(sh,{...evidence,text:bad}));
 for(const url of ['javascript:alert(1)','file:///tmp/file','http:example.org','//example.org','https://user:password@example.org','https://x.example/a\n','https://x.example/\\invalid','https://','https:///example.org','https://@example.org','https://x.example/ space'])assert.throws(()=>S.appendEvidence(sh,{...evidence,url}));
 for(const date of ['2026-02-30','2026-13-01','2026-12-27T25:00:00Z','2026-12-27T00:00:00+03:00','2026-12-27T24:00:00Z','not a date'])assert.throws(()=>S.appendEvidence(sh,{...evidence,date}));
 assert.equal(S.appendEvidence(sh,{...evidence,date:'2024-02-29'}).rows[1][2].value,'2024-02-29');
 assert.equal(S.appendEvidence(sh,{...evidence,date:'2026-12-27T00:01:02Z'}).rows[1][2].value,'2026-12-27T00:01:02Z');
});
async function browser(){
 const {chromium}=require('playwright');
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  for(const [width,lang] of [[340,'ru'],[900,'en']]){
   const context=await b.newContext({viewport:{width,height:760},offline:true});const page=await context.newPage();
   page.on('dialog',dialog=>dialog.accept());
   let errors=[],remote=[];page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>{if(/^https?:/.test(r.url()))remote.push(r.url())});
   await page.setContent('<main id="s"></main>');await page.addStyleTag({path:'ui/office-sheets.css'});await page.addScriptTag({path:'ui/office-sheets.js'});
   assert.equal(await page.evaluate(()=>typeof LiteRustOfficeSheets.mount),'function','sheets mount entry point');
   await page.evaluate(({saved,lang})=>{window.inst=LiteRustOfficeSheets.mount(document.getElementById('s'),{language:lang,sheet:saved});},{saved,lang});
   const cell=id=>page.locator('[data-cell="'+id+'"]'), act=id=>page.locator('[data-action="'+id+'"]');
   // Count full grid replacements at the actual Apply button, independent of machine speed.
   const fixture=S.createSheet(24,8);
   for(let i=0;i<24;i++){fixture.rows[i][0]=number(i+1);fixture.rows[i][1]=formula('A'+(i+1)+'*2')}
   fixture.rows[0][2]=formula('SUM(B1:B24)');
   await page.evaluate(sheet=>{
     inst.setSheet(sheet,{force:true});
     const counts=[];
     const observer=new MutationObserver(records=>{
       for(const record of records)for(const n of record.addedNodes)if(n.nodeName==='TABLE')counts.push(n.querySelectorAll('[data-cell]').length);
     });
     observer.observe(document.querySelector('.sheet-scroll'),{childList:true});
     window.takeSheetDraws=()=>counts.splice(0);window.stopSheetDraws=()=>observer.disconnect();
   },fixture);
   assert.equal(await cell('C1').innerText(),'600');
   await act('edit').fill('7');await act('apply').click();
   const edited=await page.evaluate(()=>takeSheetDraws());
   assert.equal(await cell('B1').innerText(),'14');assert.equal(await cell('C1').innerText(),'612');
   assert.equal(await cell('B24').innerText(),'48');assert.equal(await page.evaluate(()=>inst.isDirty()),true);
   assert.equal(await page.evaluate(()=>document.activeElement.dataset.cell),'A1');
   await act('apply').click();
   const unchanged=await page.evaluate(()=>takeSheetDraws());
   assert.equal(await page.evaluate(()=>document.activeElement.dataset.cell),'A1');
   assert.equal(await cell('C1').innerText(),'612');
   console.log('Apply 24×8 rebuilt grid cells:',{edited,unchanged});
   assert.ok(edited.length<=1&&unchanged.length===0,'Apply must not rebuild the grid twice on edit or at all without a draft');
   await page.evaluate(sheet=>{stopSheetDraws();inst.setSheet(sheet,{force:true})},saved);
   assert.equal(await cell('B2').innerText(),'15');await cell('B1').focus();await page.keyboard.press('ArrowRight');assert.equal(await page.evaluate(()=>document.activeElement.dataset.cell),'C1');
   await page.keyboard.press('F2');await act('edit').fill('9');await page.keyboard.press('Enter');assert.equal(await cell('B2').innerText(),'16');
   // Confirming an unchanged, imported formula-shaped string must NEVER arm it.
   await act('csv-text').fill('=2+2,"Кот, рыжий"');await act('import-text').click();
   assert.equal(await cell('A1').innerText(),'=2+2'); await cell('A1').focus();await page.keyboard.press('F2');await page.keyboard.press('Enter');assert.equal(await cell('A1').innerText(),'=2+2');
   await act('export-text').click();assert.equal(await act('csv-text').inputValue(),"'=2+2,\"Кот, рыжий\"");assert.match(await act('status').innerText(),/1/);
   await act('allow-formulas').check();await act('csv-text').fill('=2+2,=A1*2');await act('import-text').click();
   assert.equal(await cell('B1').innerText(),'8');assert.equal(await act('allow-formulas').isChecked(),false);
   const before=await page.evaluate(()=>inst.getSheet());await act('csv-text').fill('"invalid');await act('import-text').click();assert.deepEqual(await page.evaluate(()=>inst.getSheet()),before);
   await page.evaluate(saved=>inst.setSheet(saved,{force:true}),saved);const dp=page.waitForEvent('download');await act('save-file').click();
   const d=await dp;const downloaded=JSON.parse(fs.readFileSync(await d.path(),'utf8'));assert.deepEqual(downloaded,saved);
   await page.evaluate(()=>inst.setSheet(LiteRustOfficeSheets.createSheet(1,1),{force:true}));
   await act('open-file').setInputFiles({name:'example.lrsheet.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(downloaded))});
   await page.waitForFunction(()=>document.querySelector('[data-cell="C2"]')?.textContent==='7.5');
   assert.deepEqual(await page.evaluate(()=>inst.getSheet()),saved);
   // Stale file reads may not overwrite a newer draft, even if the grid never lost focus.
   await page.evaluate(()=>{const original=File.prototype.arrayBuffer;window.readEntered=false;
     File.prototype.arrayBuffer=async function(){const file=this;window.readEntered=true;await new Promise(r=>window.resumeRead=r);return original.call(file)};window.restoreRead=()=>{File.prototype.arrayBuffer=original};});
   await act('open-file').setInputFiles({name:'older.csv',mimeType:'text/csv',buffer:Buffer.from('100,200')});
   await page.waitForFunction(()=>window.readEntered);
   await cell('A1').focus();await page.keyboard.press('F2');await act('edit').fill('Свежий черновик');
   await page.evaluate(()=>{resumeRead();restoreRead()});await page.waitForFunction(()=>/изменились|changed/i.test(document.querySelector('[data-action="status"]').innerText));
   assert.equal(await act('edit').inputValue(),'Свежий черновик');await page.keyboard.press('Escape');
   // Actual UTF-8 CSV file path, one-time opt-in starts off, and malformed source leaves original intact.
   const utf=Buffer.from('=1+2,001234\r\n"Тесто, мука",42');
   await act('open-file').setInputFiles({name:'menu.csv',mimeType:'text/csv',buffer:utf});await page.waitForFunction(()=>document.querySelector('[data-cell="B2"]')?.textContent==='42');
   assert.equal(await cell('A1').innerText(),'=1+2');assert.equal(await cell('A2').innerText(),'Тесто, мука');
   const known=await page.evaluate(()=>inst.getSheet());await act('open-file').setInputFiles({name:'bad.csv',mimeType:'text/csv',buffer:Buffer.from([0xff,0xfe])});
   await page.waitForFunction(()=>/Не удалось|Could not/.test(document.querySelector('[data-action="status"]').innerText));assert.deepEqual(await page.evaluate(()=>inst.getSheet()),known);
   assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);assert.deepEqual(errors,[]);assert.deepEqual(remote,[]);
   console.log('PASS actual offline Chromium',lang,width,'navigation/edit, inert CSV, formula opt-in, error recovery, local file save/reopen, no network/overflow');++passed;
   // A keyboard user moving back up a scrolled sheet must see the focused value, not its sticky column header.
   await page.evaluate(()=>inst.setSheet(LiteRustOfficeSheets.createSheet(40,4),{force:true}));
   await cell('A1').click();
   for(let i=0;i<27;i++)await page.keyboard.press('ArrowDown');
   for(let row=27;row>=1;row--){
     await page.keyboard.press('ArrowUp');
     const visible=await page.evaluate(()=>{
       const btn=document.activeElement,rect=btn.getBoundingClientRect();
       const header=btn.closest('table').querySelector('thead th[scope=col]').getBoundingClientRect();
       return {cell:btn.dataset.cell,visibleTop:rect.top-header.bottom,
         hit:document.elementFromPoint(rect.left+rect.width/2,rect.top+rect.height/2)===btn};
     });
     assert.equal(visible.cell,'A'+row);
     assert.ok(visible.hit&&visible.visibleTop>=-1,'column header covers keyboard focus: '+JSON.stringify(visible));
   }
   assert.equal(await page.getByRole('textbox',{name:lang==='ru'?'Ячейка A1':'Cell A1',exact:true}).count(),1);
   console.log('PASS',lang,width,'focused spreadsheet cell stays visible below sticky header on ArrowUp');++passed;
   await context.close();
  }
  {
   const context=await b.newContext({viewport:{width:850,height:760},offline:true}),page=await context.newPage();
   await page.setContent('<main id="s"></main>');await page.addStyleTag({path:'ui/office-sheets.css'});await page.addScriptTag({path:'ui/office-sheets.js'});
   let dialogs=[],choosing=true,downloads=0,errors=[];page.on('pageerror',e=>errors.push(e.message));page.on('download',()=>downloads++);
   page.on('dialog',async dialog=>{dialogs.push(dialog.message());await (choosing?dialog.accept():dialog.dismiss())});
   await page.evaluate(saved=>{window.dirty=[];window.requests=[];window.inst=LiteRustOfficeSheets.mount(document.getElementById('s'),{
     language:'en',sheet:saved,onDirtyChange:v=>dirty.push(v),onSave:(snapshot,ack)=>requests.push({snapshot,ack})
   });},saved);
   const cell=id=>page.locator('[data-cell="'+id+'"]'), act=id=>page.locator('[data-action="'+id+'"]');
   const isDirty=()=>page.evaluate(()=>inst.isDirty()), events=()=>page.evaluate(()=>dirty.slice()), count=()=>page.evaluate(()=>requests.length);
   assert.equal(await page.evaluate(()=>typeof inst.isDirty),'function','dirty state API');
   assert.equal(await isDirty(),false);assert.deepEqual(await events(),[false]);
   await cell('A1').focus();await page.keyboard.press('F2');await act('edit').fill('Черновик 1');
   assert.equal(await isDirty(),true);assert.deepEqual(await events(),[false,true]);assert.equal(await cell('A1').innerText(),'Деталь');
   await page.keyboard.press('Escape');assert.equal(await isDirty(),false);assert.deepEqual(await events(),[false,true,false]);
   // A kind-only draft and keyboard-started initial text fire immediately, not just on apply.
   await act('kind').selectOption('formula');assert.equal(await isDirty(),true);await act('cancel').click();assert.equal(await isDirty(),false);
   await cell('A1').focus();await page.keyboard.press('A');assert.equal(await isDirty(),true);
   await act('edit').fill('Черновик 2');await act('save-file').click();assert.equal(await count(),1);assert.equal(await isDirty(),true);
   assert.equal(await act('save-file').isDisabled(),true);assert.equal(downloads,0);
   // Native failure and unsupported marks do not clear or forge clean state.
   assert.equal(await page.evaluate(()=>inst.markSaved(LiteRustOfficeSheets.validateSheet(requests[0].snapshot))),false);
   assert.equal(await page.evaluate(()=>Object.isFrozen(requests[0].snapshot.rows[0][0])),true);
   assert.equal(await page.evaluate(()=>requests[0].ack(false)),false);assert.equal(await isDirty(),true);assert.equal(await act('save-file').isDisabled(),false);
   await act('save-file').click();assert.equal(await count(),2);
   await cell('A1').focus();await page.keyboard.press('F2');await act('edit').fill('Новее снимка');
   assert.equal(await page.evaluate(()=>requests[0].ack(true)),false);
   assert.equal(await act('save-file').isDisabled(),true);
   assert.equal(await page.evaluate(()=>requests[1].ack(true)),false);assert.equal(await isDirty(),true);assert.equal(await act('edit').inputValue(),'Новее снимка');
   // Exact successful ACK and only that ACK marks clean.
   await act('save-file').click();assert.equal(await count(),3);assert.equal(await page.evaluate(()=>requests[2].ack(true)),true);assert.equal(await isDirty(),false);
   assert.deepEqual(await page.evaluate(()=>requests[2].snapshot.rows[0][0]),text('Новее снимка'));
   assert.equal(await page.evaluate(()=>requests[2].ack(true)),false);
   await cell('A1').focus();await page.keyboard.press('F2');await act('edit').fill('Не терять');
   const cancelDraft=await act('edit').inputValue();assert.equal(await page.evaluate(()=>inst.setSheet(LiteRustOfficeSheets.createSheet(1,1))),false);
   assert.equal(await act('edit').inputValue(),cancelDraft);
   // Both text and file import must confirm discarding the current draft.
   choosing=false;await act('csv-text').fill('11,22');await act('import-text').click();assert.equal(await dialogs.length,1);assert.equal(await act('edit').inputValue(),cancelDraft);
   // Hold this fixture's read until the test explicitly releases it: previous status is already cancellation.
   await page.evaluate(()=>{const original=File.prototype.arrayBuffer;window.cancelReadEntered=false;
     File.prototype.arrayBuffer=async function(){const file=this;window.cancelReadEntered=true;await new Promise(r=>window.resumeCancelRead=r);return original.call(file)};
     window.restoreCancelRead=()=>{File.prototype.arrayBuffer=original};});
   await act('open-file').setInputFiles({name:'other.csv',mimeType:'text/csv',buffer:Buffer.from('33,44')});
   await page.waitForFunction(()=>window.cancelReadEntered);
   assert.match(await act('status').innerText(),/did not replace/i);assert.equal(dialogs.length,1);
   // The previous cancel status is identical. A fresh confirm and a new status mutation, not that old text,
   // must both occur after the selected file has actually been read.
   const secondPrompt=page.waitForEvent('dialog');
   await page.evaluate(()=>{const status=document.querySelector('[data-action="status"]');window.freshFileCancel=false;
     const observer=new MutationObserver(()=>{if(/did not replace/i.test(status.innerText)){window.freshFileCancel=true;observer.disconnect()}});
     observer.observe(status,{childList:true,subtree:true,characterData:true});
     resumeCancelRead();restoreCancelRead();});
   const actualFilePrompt=await secondPrompt;
   assert.equal(actualFilePrompt.type(),'confirm');assert.equal(actualFilePrompt.message(),dialogs[0]);
   await page.waitForFunction(()=>window.freshFileCancel);
   assert.equal(dialogs.length,2);assert.equal(await act('edit').inputValue(),cancelDraft);assert.equal(await isDirty(),true);
   // A rejected explicit formula draft cannot be overwritten by typing on another grid cell.
   await act('kind').selectOption('formula');await act('edit').fill('не формула');
   await cell('B1').focus();await page.keyboard.press('X');
   assert.equal(await act('edit').inputValue(),'не формула');
   assert.equal(await isDirty(),true);
   assert.equal(await page.evaluate(()=>{try{inst.setSheet({version:1,rows:[]},{force:true});return false}catch{return inst.isDirty()}}),true);
   assert.equal(await act('edit').inputValue(),'не формула');
   // A confirmed force replacement gets a clean baseline; invalid force never clears current data.
   assert.equal(await page.evaluate(()=>inst.setSheet(LiteRustOfficeSheets.createSheet(1,1),{force:true})),true);assert.equal(await isDirty(),false);
   // Import that completes while the pane is hidden still notifies the host synchronously when applied.
   await page.evaluate(()=>{const original=File.prototype.arrayBuffer;window.entered=false;
     File.prototype.arrayBuffer=async function(){const file=this;window.entered=true;await new Promise(r=>window.resumeRead=r);return original.call(file)};window.restoreRead=()=>{File.prototype.arrayBuffer=original};});
   choosing=true;await act('open-file').setInputFiles({name:'hidden.csv',mimeType:'text/csv',buffer:Buffer.from('33,44')});await page.waitForFunction(()=>window.entered);
   await page.evaluate(()=>{document.getElementById('s').hidden=true;resumeRead();restoreRead()});
   await page.waitForFunction(()=>inst.isDirty());assert.equal((await events()).at(-1),true);
   assert.deepEqual(await page.evaluate(()=>inst.getSheet()),S.importCSV('33,44'));
   await page.evaluate(()=>{document.getElementById('s').hidden=false});
   // Only the exact outstanding snapshot may be manually acknowledged.
   await act('save-file').click();assert.equal(await count(),4);
   assert.equal(await page.evaluate(()=>inst.markSaved(requests[3].snapshot)),true);assert.equal(await isDirty(),false);
   assert.equal(await page.evaluate(()=>requests[3].ack(true)),false);
   // Standalone download cannot pretend to have saved; replacement confirmation must be explicit.
   await page.evaluate(()=>{inst.destroy();window.inst=LiteRustOfficeSheets.mount(document.getElementById('s'),{language:'en'})});
   await cell('A1').focus();await page.keyboard.press('F2');await act('edit').fill('offline');
   const download=page.waitForEvent('download');await act('save-file').click();await download;assert.equal(await isDirty(),true);
   assert.deepEqual(errors,[]);
   console.log('PASS exact dirty notifications, uncommitted edits, failed/stale ACK, cancellation, confirmed discard, hidden async import, standalone download not acknowledged');++passed;
   await context.close();
  }
  {
   const context=await b.newContext({viewport:{width:850,height:760},offline:true}),page=await context.newPage();
   await page.setContent('<main id="s"></main>');await page.addStyleTag({path:'ui/office-sheets.css'});await page.addScriptTag({path:'ui/office-sheets.js'});
   let downloads=0;page.on('download',()=>downloads++);
   const imported={version:1,rows:[[text('Итого'),text('15'),text('=SUM(A1:B1)')]]};
   const newer={version:1,rows:[[text('Новый лист'),text('42'),text('=7+8')]]};
   await page.evaluate(saved=>{window.dirty=[];window.requests=[];window.changes=[];window.inst=LiteRustOfficeSheets.mount(document.getElementById('s'),{
      language:'en',sheet:saved,onDirtyChange:v=>dirty.push(v),onChange:v=>changes.push(v),onSave:(snapshot,ack)=>requests.push({snapshot,ack})
   });},saved);
   assert.equal(await page.evaluate(next=>inst.setSheet(next,{unsaved:true}),imported),true);
   assert.equal(await page.evaluate(()=>inst.isDirty()),true,'explicit imported sheet immediately reports unsaved');
   assert.deepEqual(await page.evaluate(()=>dirty.slice()),[false,true]);
   assert.deepEqual(await page.evaluate(()=>changes.slice()),[imported]);assert.equal(await page.evaluate(()=>requests.length),0);assert.equal(downloads,0);
   assert.equal(await page.locator('[data-cell="C1"]').innerText(),'=SUM(A1:B1)'); // values-as-text, not a formula
   // An import may not silently overwrite dirty sheet, and must not initiate save.
   assert.equal(await page.evaluate(next=>inst.setSheet(next,{unsaved:true}),newer),false);
   assert.deepEqual(await page.evaluate(()=>inst.getSheet()),imported);
   const save=page.locator('[data-action="save-file"]');
   await save.click();assert.equal(await page.evaluate(()=>requests.length),1);
   assert.equal(await page.evaluate(()=>requests[0].ack(false)),false);assert.equal(await page.evaluate(()=>inst.isDirty()),true);
   await save.click();assert.equal(await page.evaluate(()=>requests.length),2);
   // A later, explicitly confirmed unsaved import invalidates the previous snapshot acknowledgment.
   assert.equal(await page.evaluate(next=>inst.setSheet(next,{force:true,unsaved:true}),newer),true);
   assert.equal(await page.evaluate(()=>requests[1].ack(true)),false);assert.equal(await page.evaluate(()=>inst.isDirty()),true);
   assert.deepEqual(await page.evaluate(()=>inst.getSheet()),newer);
   await save.click();assert.equal(await page.evaluate(()=>requests.length),3);
   assert.deepEqual(await page.evaluate(()=>requests[2].snapshot),newer);
   assert.equal(await page.evaluate(()=>requests[2].ack(true)),true);assert.equal(await page.evaluate(()=>inst.isDirty()),false);
   assert.deepEqual(await page.evaluate(()=>dirty.slice()),[false,true,false]);
   assert.equal(await page.evaluate(next=>inst.setSheet(next),imported),true);assert.equal(await page.evaluate(()=>inst.isDirty()),false);
   assert.deepEqual(await page.evaluate(()=>changes.slice()),[imported,newer]);assert.equal(downloads,0);
   console.log('PASS explicit host XLSX values-as-text import dirty, replacement guard, failed/stale/exact native ack and clean load default');++passed;
   await context.close();
  }
  {
   const context=await b.newContext({viewport:{width:340,height:760},offline:true}),page=await context.newPage();
   const remotes=[],errors=[];page.on('request',r=>{if(/^https?:/.test(r.url()))remotes.push(r.url())});page.on('pageerror',e=>errors.push(e.message));
   await page.setContent('<aside id="preview"></aside><main id="s"></main>');
   await page.addStyleTag({path:'ui/office-sheets.css'});await page.addScriptTag({path:'ui/office-sheets.js'});
   await page.evaluate(({saved,evidence})=>{
     window.dirty=[];window.adds=[];window.cancels=0;window.saves=0;
     const S=LiteRustOfficeSheets;window.inst=S.mount(document.getElementById('s'),{language:'en',sheet:saved,onDirtyChange:v=>dirty.push(v),onSave:()=>saves++});
     window.openPreview=()=>S.mountEvidencePreview(document.getElementById('preview'),{
       language:'en',evidence,onCancel:()=>cancels++,onAdd:quote=>{
         adds.push({frozen:Object.isFrozen(quote),quote});
         return inst.setSheet(S.appendEvidence(inst.getSheet(),quote),{force:true,unsaved:true});
       }});
     window.card=openPreview();
   },{saved,evidence});
   const panel=page.locator('[data-evidence-preview]'), cell=id=>page.locator('[data-cell="'+id+'"]');
   const add=panel.getByRole('button',{name:'Add to sheet'}),cancel=panel.getByRole('button',{name:'Cancel'});
   assert.equal(await panel.locator('[data-evidence-field="text"]').textContent(),evidence.text);
   assert.equal(await panel.locator('[data-evidence-field="url"]').textContent(),evidence.url);
   assert.equal(await panel.locator('[data-evidence-field="date"]').textContent(),evidence.date);
   assert.equal(await panel.locator('img,a,script').count(),0);assert.deepEqual(await page.evaluate(()=>dirty),[false]);
   await page.evaluate(()=>{window.staleAdd=document.querySelector('[data-action="add-evidence"]')});
   await cancel.click();assert.equal(await panel.count(),0);assert.equal(await page.evaluate(()=>cancels),1);
   await page.evaluate(()=>staleAdd.click());assert.deepEqual(await page.evaluate(()=>adds),[]);
   assert.deepEqual(await page.evaluate(()=>inst.getSheet()),saved);assert.deepEqual(await page.evaluate(()=>adds),[]);
   // Changes made while preview is open are not overwritten: callback appends to the current sheet.
   await page.evaluate(()=>window.card=openPreview());await cell('A1').focus();await page.keyboard.press('F2');await page.locator('[data-action="edit"]').fill('Свежая работа');
   await add.click();assert.equal(await panel.count(),0);assert.equal(await page.evaluate(()=>inst.isDirty()),true);
   const actual=await page.evaluate(()=>inst.getSheet());assert.deepEqual(actual.rows[0],[text('Свежая работа'),number(7),number(8)]);
   assert.deepEqual(actual.rows[2],[text(evidence.text),text(evidence.url),text(evidence.date)]);
   assert.equal(await page.evaluate(()=>saves),0);assert.deepEqual(await page.evaluate(()=>adds),[{frozen:true,quote:evidence}]);
   // Replaying a destroyed preview does not add another row; full-sheet error retains preview and all cells.
   await page.evaluate(()=>{card.destroy();inst.setSheet(LiteRustOfficeSheets.createSheet(128,3),{force:true});window.card=openPreview()});
   const before=await page.evaluate(()=>inst.getSheet());await add.click();
   assert.equal(await panel.count(),1);assert.match(await panel.getByRole('status').innerText(),/could not add/i);
   assert.deepEqual(await page.evaluate(()=>inst.getSheet()),before);assert.equal(await page.evaluate(()=>inst.isDirty()),false);
   await cancel.click();assert.equal(await panel.count(),0);assert.equal(await page.evaluate(()=>cancels),2);
   // Invalid pending editor data also blocks Add without consuming the draft.
   await page.evaluate(()=>{inst.setSheet(LiteRustOfficeSheets.createSheet(1,1),{force:true});window.card=openPreview()});
   await cell('A1').focus();await page.keyboard.press('F2');await page.locator('[data-action="kind"]').selectOption('formula');
   await page.locator('[data-action="edit"]').fill('не формула');
   await add.click();assert.equal(await panel.count(),1);assert.equal(await page.locator('[data-action="edit"]').inputValue(),'не формула');assert.equal(await page.evaluate(()=>inst.isDirty()),true);
   await cancel.click();assert.equal(await page.locator('[data-action="edit"]').inputValue(),'не формула');
   // RU labels, literal very long URL, no overflow or action on mount.
   await page.evaluate(()=>{window.card=LiteRustOfficeSheets.mountEvidencePreview(document.getElementById('preview'),{
       language:'ru',evidence:{text:'Цитата',url:'https://example.org/'+'x'.repeat(1900),date:'2026-12-27'},onAdd:()=>{throw new Error('must not add on mount')}
   })});assert.equal(await panel.getByRole('button',{name:'Добавить в таблицу'}).count(),1);
   assert.equal((await panel.locator('[data-evidence-field="url"]').textContent()).length,1920);
   assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
   await panel.getByRole('button',{name:'Отмена'}).click();

   assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);assert.deepEqual(remotes,[]);assert.deepEqual(errors,[]);
   console.log('PASS evidence preview explicit add/cancel, live current draft preservation, full-sheet error, literal text, no network/overflow');++passed;
   await context.close();
  }
 }finally{await b.close()}
}
(async()=>{if(!process.argv.includes('--unit'))await browser();console.log('TOTAL',passed,'PASS')})().catch(e=>{console.error(e);process.exitCode=1});
