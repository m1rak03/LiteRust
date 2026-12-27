const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
(async()=>{
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  const p=await b.newPage({viewport:{width:720,height:800}}),errors=[];p.on('pageerror',e=>errors.push(e.message));
  await p.setContent('<main id="host"></main>');
  for(const name of ['editor','print','sheets','formats','host'])await p.addScriptTag({content:fs.readFileSync('ui/office-'+name+'.js','utf8')});
  await p.evaluate(()=>{window.sent=[];window.active=true;window.host=LiteRustOfficeHost.mount(document.querySelector('#host'),{language:'en',send:(action,data)=>sent.push({action,...data}),isActive:()=>window.active});});
  const last=()=>p.evaluate(()=>sent.at(-1)),revision={session:'0123456789abcdef0123456789abcdef',sequence:0};
  const source={title:'Old draft',blocks:[{kind:'paragraph',runs:[{text:'Existing draft'}]}]};
  let load=await last();await p.evaluate(({load,revision,source})=>host.reply({request:load.request,ok:true,revision,document:source}),{load,revision,source});
  await p.locator('.office-editor__title').fill('Edited draft');
  const png=fs.readFileSync('tools/office-image-canvas.fixture.b64','utf8').trim();
  const doc={title:'Заявление',blocks:[{kind:'paragraph',runs:[{text:'Проверка печати № 71',bold:true}]},{kind:'table',rows:[[{runs:[{text:'Ячейка'}]},{runs:[{text:'Значение',italic:true}]}]]},{kind:'image',png,alt:'Альтернативный текст'}]};
  const docx=Buffer.from(await p.evaluate(async doc=>Array.from(await LiteRustOfficeFormats.exportDocxChecked(doc)),doc));
  p.once('dialog',d=>d.dismiss());
  await p.locator('#office-import-docx').setInputFiles({name:'sample.docx',mimeType:'application/vnd.openxmlformats-officedocument.wordprocessingml.document',buffer:docx});
  assert.equal(await p.locator('.office-editor__title').inputValue(),'Edited draft');assert.equal(await p.evaluate(()=>sent.filter(x=>x.action==='office_import_document').length),0);
  p.once('dialog',d=>d.accept());
  await p.locator('#office-import-docx').setInputFiles({name:'sample.docx',mimeType:'application/vnd.openxmlformats-officedocument.wordprocessingml.document',buffer:docx});
  await p.waitForFunction(()=>sent.some(x=>x.action==='office_import_document'));const request=await last();assert.equal(request.action,'office_import_document');assert.deepEqual(request.document,doc);assert.equal(request.discard,true);
  assert(await p.locator('#office-editor-host').evaluate(x=>x.inert));
  const newRev={session:'fedcba9876543210fedcba9876543210',sequence:0};
  await p.evaluate(({request,newRev,doc})=>host.reply({request:request.request,ok:true,revision:newRev,document:doc}),{request,newRev,doc});
  assert.equal(await p.locator('.office-editor__title').inputValue(),'Заявление');assert(await p.locator('.office-editor__status[data-state=dirty]').isVisible());
  assert.equal((await last()).dirty,true);
  await p.locator('#office-sheets').click();
  const grid=[['0012','=1+2'],['Текст','7']];
  const xlsx=Buffer.from(await p.evaluate(grid=>Array.from(LiteRustOfficeFormats.exportXlsx(grid)),grid));
  await p.locator('#office-import-xlsx').setInputFiles({name:'sample.xlsx',mimeType:'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',buffer:xlsx});
  await p.waitForFunction(()=>sent.some(x=>x.action==='office_sheet_dirty'&&x.dirty));
  await p.locator('#office-sheet-host [data-action=save-file]').click();
  const sheetSave=await last();assert.equal(sheetSave.action,'office_sheet_save');assert.deepEqual(sheetSave.sheet.rows,grid.map(row=>row.map(value=>({kind:'text',value}))));
  await p.evaluate(({sheetSave,newRev})=>host.reply({request:sheetSave.request,ok:true,revision:newRev}),{sheetSave,newRev});
  assert.equal((await last()).sheet_dirty,false);
  // A slow selected file from a tab that went away must not replace its current document.
  await p.locator('#office-documents').click();
  await p.evaluate(()=>{const original=File.prototype.arrayBuffer;window.readEntered=false;File.prototype.arrayBuffer=async function(){const f=this;window.readEntered=true;await new Promise(r=>window.releaseRead=r);return original.call(f)};window.restoreRead=()=>File.prototype.arrayBuffer=original;});
  p.once('dialog',d=>d.accept());
  await p.locator('#office-import-docx').setInputFiles({name:'slow.docx',mimeType:'application/vnd.openxmlformats-officedocument.wordprocessingml.document',buffer:docx});
  await p.waitForFunction(()=>window.readEntered);
  await p.evaluate(()=>{window.active=false;window.releaseRead();window.restoreRead();});
  await p.waitForFunction(()=>/import cancelled/i.test(document.querySelector('#office-status').innerText));assert.equal(await p.evaluate(()=>sent.filter(x=>x.action==='office_import_document').length),1);
  assert.deepEqual(errors,[]);
  console.log('PASS actual DOCX and XLSX import host, discard cancellation, dirty imported draft, literal cells, stale file rejected');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exit(1)});
