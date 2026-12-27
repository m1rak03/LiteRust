// Chromium is run offline; poppler-utils (pdfinfo, pdftotext) checks the produced PDF.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

const documentA = {
  title: 'Заявление',
  blocks: [
    { kind: 'heading2', runs: [{ text: 'Для проверки' }] },
    { kind: 'paragraph', runs: [{ text: 'Проверка ', bold: true }, { text: 'печати № 71' }] },
    { kind: 'paragraph', runs: [{ text: 'Второй абзац', italic: true, underline: true }] },
    { kind: 'number', runs: [{ text: 'Один' }] }, { kind: 'number', runs: [{ text: 'Два' }] },
    { kind: 'bullet', runs: [{ text: 'Пункт' }] },
    { kind: 'paragraph', runs: [{ text: 'Текст: 5 < 7 & <figure>образец</figure>.' }] }
  ]
};
const source = { documentId: '021d0c5a1732441eb420e45f37243407', revision: 8 };
const baseOptions = { ...source, paper: 'A4', orientation: 'portrait', margins: 18 };

function readPdf(file, width, height) {
  const info = execFileSync('pdfinfo', [file], {encoding:'utf8'});
  assert.match(info, /^Pages:\s+1\s*$/m);
  const dims = /^Page size:\s*([\d.]+) x ([\d.]+) pts/m.exec(info);
  assert(dims, info);
  assert(Math.abs(Number(dims[1]) - width) < 1 && Math.abs(Number(dims[2]) - height) < 1, info);
  return execFileSync('pdftotext', ['-enc', 'UTF-8', '-layout', file, '-'], {encoding:'utf8'});
}

(async () => {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'literust-office-print-'));
  const browser = await chromium.launch({headless:true});
  try {
    const ctx = await browser.newContext({offline:true});
    const network = [], errors = [];
    ctx.on('request', request => { if (/^(?:https?|file):/i.test(request.url())) network.push(request.url()); });
    ctx.on('page', page => page.on('pageerror', e => errors.push(e.message)));
    const editor = await ctx.newPage(), preview = await ctx.newPage(), ordinary = await ctx.newPage();
    await ordinary.setContent('<main>ДРУГАЯ СТРАНИЦА</main>');
    await editor.setContent('<main>Office editor, not printable chrome</main>');
    const file = path.join(__dirname, '..', 'ui', 'office-print.js');
    if (fs.existsSync(file)) await editor.addScriptTag({content:fs.readFileSync(file,'utf8')});
    assert.equal(await editor.evaluate(() => typeof window.LiteRustOfficePrint?.prepare), 'function',
      'editor must expose explicit Office print preparation');
    const html = await editor.evaluate(({doc,opts}) => {
      window.fixture = doc;
      window.preview = LiteRustOfficePrint.prepare(doc,opts);
      return preview.html;
    },{doc:documentA,opts:baseOptions});
    assert.equal(await editor.evaluate(() => Object.isFrozen(preview)), true);
    for (const [candidate,want] of [[source,true],[{...source,revision:9},false],
      [{...source,documentId:'01de15e5b2d943c89e2bb718f2f28291'},false],[{...source,revision:'8'},false],[null,false]]) {
      assert.equal(await editor.evaluate(s=>LiteRustOfficePrint.matchesSource(preview,s),candidate),want);
    }
    assert.equal(await editor.evaluate(s=>LiteRustOfficePrint.matchesSource({...preview},s),source),false);
    assert.equal(await editor.evaluate(() => {
      fixture.title = 'Поздняя правка';
      fixture.blocks[1].runs[0].text='Заменено';
      return preview.html;
    }),html);
    console.log('PASS immutable snapshot, exact document/revision and no forged clone');

    await preview.setContent(html);
    assert.equal(await preview.title(),'Заявление');
    assert.equal(await preview.locator('h2').textContent(),'Для проверки');
    assert.equal(await preview.locator('ol > li').count(),2);
    assert.equal(await preview.locator('ul > li').count(),1);
    assert.equal(await preview.locator('strong').textContent(),'Проверка ');
    assert.equal(await preview.locator('em u, u em').textContent(),'Второй абзац');
    assert.equal(await preview.locator('figure,script,iframe,img,object,embed,a,form,link').count(),0);
    assert.match(await preview.locator('body').innerText(),/<figure>образец<\/figure>/);
    assert.deepEqual(network,[]);
    console.log('PASS structured formatting and lists, markup displayed literally, no external resources');

    await ordinary.bringToFront();
    assert.equal(await ordinary.locator('main').innerText(),'ДРУГАЯ СТРАНИЦА');
    await preview.bringToFront();
    const outfile = path.join(temp,'office-a4.pdf');
    await preview.pdf({path:outfile,preferCSSPageSize:true,displayHeaderFooter:false});
    const pdf = readPdf(outfile,595.276,841.89);
    for (const expected of ['Заявление','Проверка печати № 71','Второй абзац','<figure>образец</figure>']) {
      assert(pdf.includes(expected),pdf);
    }
    for (const absent of ['ДРУГАЯ СТРАНИЦА','Поздняя правка','Заменено','Office editor']) assert(!pdf.includes(absent),pdf);
    const bbox = execFileSync('pdftotext',['-bbox',outfile,'-'],{encoding:'utf8'});
    const x = /<word xMin="([\d.]+)"[^>]*>Заявление<\/word>/.exec(bbox);
    assert(x && Math.abs(+x[1] - 18*72/25.4)<2, '18 mm margin missing in PDF: '+bbox.slice(0,950));
    console.log('PASS parsed A4 PDF: intended Cyrillic text, measured 18 mm margin, no other tab, late edits or chrome');
    const landscape = await editor.evaluate(({doc,opts})=> LiteRustOfficePrint.prepare(doc,opts).html,
      {doc:documentA,opts:{...baseOptions,paper:'Letter',orientation:'landscape',margins:0}});
    await preview.setContent(landscape);
    const letter=path.join(temp,'office-letter.pdf');
    await preview.pdf({path:letter,preferCSSPageSize:true,displayHeaderFooter:false});
    assert(readPdf(letter,792,612).includes('Проверка печати № 71'));
    console.log('PASS parsed Letter landscape PDF');

    // Shrinking the preview window scales the displayed paper margins, not the PDF.
    const narrow = await editor.evaluate(({doc,opts}) => LiteRustOfficePrint.prepare(doc,{...opts,margins:40}).html,
      {doc:documentA,opts:baseOptions});
    await preview.setViewportSize({width:280,height:500});
    await preview.setContent(narrow);
    const shape = await preview.evaluate(() => {
      const body=document.body, css=getComputedStyle(body);
      return {available:body.clientWidth-parseFloat(css.paddingLeft)-parseFloat(css.paddingRight),
        total:document.documentElement.scrollWidth, width:innerWidth};
    });
    assert(shape.total<=shape.width && shape.available>=165,'narrow maximum-margin Office sheet must remain legible: '+JSON.stringify(shape));
    console.log('PASS narrow 280px preview with maximum margins; no horizontal overflow');

    const multi = await editor.evaluate(({doc,opts}) => {
      const longDoc = {title:doc.title, blocks:Array.from({length:210},(_,i) => (
        {kind:'paragraph',runs:[{text:'Строка '+i+' для проверки перехода между листами.'}]}
      ))};
      return LiteRustOfficePrint.prepare(longDoc,opts).html;
    },{doc:documentA,opts:baseOptions});
    await preview.setContent(multi);
    const multipage = path.join(temp,'multi.pdf');
    await preview.pdf({path:multipage,preferCSSPageSize:true,displayHeaderFooter:false});
    assert(Number(/^Pages:\s+(\d+)/m.exec(execFileSync('pdfinfo',[multipage],{encoding:'utf8'}))[1]) > 1);
    const text = execFileSync('pdftotext',['-enc','UTF-8',multipage,'-'],{encoding:'utf8'});
    const lines = [...text.matchAll(/Строка (\d+) для проверки перехода между листами\./g)].map(m=>Number(m[1]));
    assert.deepEqual(lines,Array.from({length:210},(_,i)=>i),'no lost/duplicate/reordered rows at page breaks');
    console.log('PASS multipage PDF: 210 paragraphs in original order');

    await editor.evaluate(({doc,opts})=>{
      const rejected = (d,o) => { try { LiteRustOfficePrint.prepare(d,o); } catch { return; } throw new Error('Invalid Office input accepted'); };
      for (const override of [{documentId:''},{revision:-1},{revision:0.5},{revision:'8'},
        {paper:'A3'},{orientation:'sideways'},{margins:41},{margins:-1},{margins:'18mm'}]) rejected(doc,{...opts,...override});
      const options={...opts,revision:0};
      const makeText = text => ({title:'',blocks:[{kind:'paragraph',runs:[{text}]}]});
      LiteRustOfficePrint.prepare({...makeText(''),title:'я'.repeat(256)},options);
      LiteRustOfficePrint.prepare(makeText('Текст 🐑'),options);
      rejected({...makeText(''),title:'я'.repeat(257)},options);
      rejected(makeText('a'.repeat(512*1024)),options); // JSON overhead puts this over 512 KiB.
      rejected(makeText('\0'),options);
      rejected(makeText(String.fromCharCode(0xd800)),options);
      rejected({title:'',blocks:Array(2049).fill({kind:'paragraph',runs:[]})},options);
      rejected({title:'',blocks:[{kind:'paragraph',runs:Array(4097).fill({text:''})}]},options);
      rejected(doc,{...opts,documentId:opts.documentId+'\n'});
      for (const bad of [null, {title:8,blocks:[]}, {title:'Hi',blocks:[{kind:'other',runs:[]}]},
        {title:'Hi',blocks:[{kind:'paragraph',runs:[{text:2}]}]},
        {title:'Hi',blocks:[{kind:'paragraph',runs:[{text:'Hello',bold:'false'}]}]}]) rejected(bad,opts);
    },{doc:documentA,opts:baseOptions});
    assert.deepEqual(errors,[]);
    assert.deepEqual(network,[]);
    console.log('PASS bounds and invalid document/identity/layout refused; zero external requests and page errors');
    if (process.env.LITERUST_OFFICE_PRINT_QA_DIR) {
      for (const [sourceFile,filename] of [[outfile,'office-a4.pdf'],[letter,'office-letter-landscape.pdf']])
        fs.copyFileSync(sourceFile,path.join(process.env.LITERUST_OFFICE_PRINT_QA_DIR,filename));
    }
  } finally {
    await browser.close();
    fs.rmSync(temp,{recursive:true,force:true});
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
