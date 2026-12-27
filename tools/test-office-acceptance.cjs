'use strict';

// Default: real Office component integration with a temporary test persistence host.
// --oracle: prove the PDF verifier rejects wrong output (NOT product validation).
// For actual Windows output use verify-office-acceptance-pdf.py on the same fixture.
const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { chromium } = require('playwright');
const f = require('./office-acceptance.fixture.json');
const root = path.resolve(__dirname, '..');
const python = process.env.LITERUST_PDF_TEST_PYTHON || (process.platform === 'win32' ? 'python' : 'python3');
const verifier = path.join(__dirname, 'verify-office-acceptance-pdf.py');
const options = { documentId:f.documentId, revision:f.revision, paper:'A4', orientation:'portrait', margins:15 };
const documentV1 = () => ({ title:f.title, blocks:f.paragraphs.map(text => ({ kind:'paragraph', runs:[{text}] })) });

function verify(file, rejection) {
  const result = spawnSync(python, [verifier, file], {encoding:'utf8'});
  if (result.error) throw result.error;
  // A broken parser/dependency is NOT a valid expected rejection.
  if (rejection) {
    assert.notEqual(result.status, 0, 'Rejected fixture unexpectedly passed');
    assert.match(result.stderr, rejection);
  } else {
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /PASS portrait A4/);
  }
}

async function oracle(context, dir) {
  const cases = [
    ['valid', f.paragraphs, 'A4', null],
    ['foreign', [...f.paragraphs, f.foreign], 'A4', /unexpected fixture marker: foreign/],
    ['other-window', [...f.paragraphs, f.otherWindow], 'A4', /unexpected fixture marker: otherWindow/],
    ['stale', [...f.paragraphs, f.stale], 'A4', /unexpected fixture marker: stale/],
    ['missing', [f.paragraphs[0]], 'A4', /Missing or misordered/],
    ['reordered', [...f.paragraphs].reverse(), 'A4', /Missing or misordered/],
    ['letter', f.paragraphs, 'Letter', /portrait A4 page boxes/],
    ['two-pages', f.paragraphs, 'A4', /exactly one fixture page/],
  ];
  const p = await context.newPage();
  for (const [name, paragraphs, paper, rejection] of cases) {
    await p.setContent('<meta charset="utf-8"><main></main>');
    await p.evaluate(({title, paragraphs, extra})=>{
      document.body.replaceChildren();
      for (const text of [title,...paragraphs]) {
        const paragraph = document.createElement('p'); paragraph.textContent = text; document.body.append(paragraph);
      }
      if (extra) {
        const duplicate = document.createElement('p'); duplicate.style.breakBefore='page';
        duplicate.textContent=title; document.body.append(duplicate);
      }
    },{title:f.title, paragraphs, extra:name==='two-pages'});
    const file = path.join(dir,name+'.pdf');
    await p.pdf({path:file,format:paper});
    verify(file,rejection);
  }
  await p.close();
  console.log('PASS verifier controls: 1 correct fixture, 7 incorrect fixtures rejected. No product claim.');
}

async function mount(context, identity=options) {
  const p = await context.newPage();
  await p.setContent('<meta charset="utf-8"><main id="editor"></main>');
  await p.addScriptTag({path:path.join(root,'ui','office-editor.js')});
  await p.addScriptTag({path:path.join(root,'ui','office-print.js')});
  await p.evaluate(opts=>{
    window.requests=[];
    window.previews=[];
    window.editor=window.LiteRustOfficeEditor.mount(document.querySelector('#editor'),{
      language:'ru',
      onSave(doc,ack){window.requests.push({doc,ack});},
      onPreview(doc){window.previews.push(window.LiteRustOfficePrint.prepare(doc,opts));},
      onDirtyChange(){}
    });
  }, identity);
  return p;
}

async function testComponents(context, directory) {
  for (const file of ['ui/office-editor.js','ui/office-print.js']) {
    assert.ok(fs.existsSync(path.join(root,file)), 'Missing real product module: '+file);
  }
  const first = await mount(context);
  const initial = {title:f.stale,blocks:[{kind:'paragraph',runs:[]}]};
  assert.notEqual(await first.evaluate(doc=>editor.setDocument(doc), initial),false);
  const title = first.getByRole('textbox',{name:'Название документа',exact:true});
  await title.fill(f.title);
  const body = first.getByRole('textbox',{name:'Текст документа',exact:true});
  await body.click();
  await first.keyboard.insertText(f.paragraphs[0]);
  await body.press('Enter');
  await first.keyboard.insertText(f.paragraphs[1]);
  const save = first.getByRole('button',{name:'Сохранить',exact:true});
  assert.equal(await first.evaluate(()=>editor.isDirty()),true);
  await save.click();
  await first.waitForFunction(()=>requests.length===1);
  await first.evaluate(()=>requests[0].ack(false));
  assert.equal(await first.evaluate(()=>editor.isDirty()),true,'failed save cannot clean draft');
  await save.click();
  await first.waitForFunction(()=>requests.length===2);
  const actual = await first.evaluate(()=>requests[1].doc);
  assert.equal(actual.title,f.title);
  assert.deepEqual(actual.blocks.map(b=>b.runs.map(r=>r.text).join('')),f.paragraphs);
  const file = path.join(directory,'office-doc-test-host.json');
  // Only the transport is a test adapter. No claim about native Windows file dialogs/atomic writes.
  fs.writeFileSync(file,JSON.stringify(actual),{encoding:'utf8',flag:'wx'});
  await title.fill('Черновик после сохранения');
  await first.evaluate(()=>requests[1].ack(true));
  assert.equal(await first.evaluate(()=>editor.isDirty()),true,'late successful save cannot clear newer edits');
  assert.equal(await first.evaluate(doc=>editor.setDocument(doc),actual),false,'dirty replacement must be rejected');
  await first.close();

  const office = await mount(context);
  const reopened = JSON.parse(fs.readFileSync(file,'utf8'));
  assert.notEqual(await office.evaluate(doc=>editor.setDocument(doc),reopened),false);
  assert.equal(await office.evaluate(()=>editor.isDirty()),false);
  const visibleText=await office.getByRole('textbox',{name:'Текст документа',exact:true}).innerText();
  for(const text of f.paragraphs) assert.ok(visibleText.includes(text),'reopened body missing '+text);
  await office.getByRole('button',{name:'Предпросмотр',exact:true}).click();
  await office.waitForFunction(()=>previews.length===1);
  // Actual separate Playwright pages, deliberately no native IPC on the ordinary page.
  const normal = await context.newPage();
  await normal.setContent('<meta charset="utf-8"><main></main>');
  await normal.locator('main').evaluate((el,s)=>el.textContent=s,f.foreign);
  await normal.bringToFront();
  const peer = await mount(context, {...options,documentId:f.otherDocumentId});
  const otherDocument=documentV1(); otherDocument.title=f.otherWindow;
  await peer.evaluate(doc=>editor.setDocument(doc),otherDocument);
  await peer.bringToFront();
  await peer.getByRole('button',{name:'Предпросмотр',exact:true}).click();
  const peerSnapshot=await peer.evaluate(()=>previews[0]);
  assert.ok(peerSnapshot.html.includes(f.otherWindow),'must actually prepare distinct other-window content');
  await office.bringToFront();
  const html=await office.evaluate(({id,rev,other,peerSnapshot})=>{
    const snap=previews[0], print=window.LiteRustOfficePrint;
    if(!print.matchesSource(snap,{documentId:id,revision:rev})
      || print.matchesSource(snap,{documentId:other,revision:rev})
      || print.matchesSource(snap,{documentId:id,revision:rev+1})
      || print.matchesSource(peerSnapshot,{documentId:other,revision:rev})
      || print.matchesSource({...snap},{documentId:id,revision:rev})) throw Error('source identity mismatch');
    return snap.html;
  },{id:f.documentId,rev:f.revision,other:f.otherDocumentId,peerSnapshot});
  await office.getByRole('textbox',{name:'Название документа',exact:true}).fill(f.stale);
  assert.equal(await office.evaluate(()=>previews[0].html),html,'prepared revision changed after edit');
  const preview=await context.newPage();
  await preview.setContent(html);
  await preview.evaluate(()=>document.fonts.ready);
  const pdf=path.join(directory,'office-fixture.pdf');
  await preview.pdf({path:pdf,preferCSSPageSize:true});
  verify(pdf);
  console.log('PASS editor → save/retry/late acknowledgement → reopen → revision-bound preview → Cyrillic A4 PDF. Chromium and test file host only.');
  console.log('PENDING separate gates: real LiteRust service and persistence, ordinary Ctrl+P, Windows native dialog cancellation and native output.');
}

(async()=>{
  const args=process.argv.slice(2);
  assert.ok(!args.length || args.length===1 && args[0]==='--oracle','Usage: test-office-acceptance.cjs [--oracle]');
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),'literust-office-qa-'));
  let browser;
  try {
    browser=await chromium.launch({headless:true,...(process.env.LITERUST_TEST_CHROMIUM?{executablePath:process.env.LITERUST_TEST_CHROMIUM}:{})});
    const context=await browser.newContext({offline:true,serviceWorkers:'block'});
    const remote=[],errors=[];
    context.on('request',r=>{if(/^https?:/i.test(r.url()))remote.push(r.url())});
    context.on('page',p=>p.on('pageerror',e=>errors.push(e.message)));
    if(args[0]==='--oracle')await oracle(context,dir);
    else await testComponents(context,dir);
    assert.deepEqual(remote,[],'Office fixture requested remote content');
    assert.deepEqual(errors,[],'unexpected browser errors');
    if(process.env.LITERUST_OFFICE_OUTPUT && !args.length) {
      // Do not replace a user file. Intended only for retaining a test artifact.
      fs.copyFileSync(path.join(dir,'office-fixture.pdf'),process.env.LITERUST_OFFICE_OUTPUT,fs.constants.COPYFILE_EXCL);
    }
  } finally {
    try { if(browser) await browser.close(); }
    finally { fs.rmSync(dir,{recursive:true,force:true,maxRetries:3,retryDelay:200}); }
  }
})().catch(e=>{console.error(e);process.exitCode=1});
