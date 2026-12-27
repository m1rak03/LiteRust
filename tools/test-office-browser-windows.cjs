// Actual Browser service/toolbar native acceptance, not a Chromium replacement.
'use strict';
const assert=require('node:assert/strict');
const {spawn,execFileSync}=require('node:child_process');
const {once}=require('node:events');
const {randomBytes}=require('node:crypto');
const fs=require('node:fs');
const http=require('node:http');
const os=require('node:os');
const path=require('node:path');
const fixture=require('./office-acceptance.fixture.json');

async function run(){
  assert.equal(process.platform,'win32','Real Windows/WebView2 required');
  assert.equal(process.argv.length,3,'Usage: node tools/test-office-browser-windows.cjs path/to/literust-browser.exe');
  const exe=fs.realpathSync(process.argv[2]);
  const python=process.env.LITERUST_PDF_TEST_PYTHON||'python';
  execFileSync(python,['-c','import pypdf']);
  const base=fs.realpathSync(process.env.RUNNER_TEMP||process.env.LITERUST_TEST_TEMP||os.tmpdir());
  const root=fs.mkdtempSync(path.join(base,'literust-office-fixture-'));
  const token=randomBytes(16).toString('hex');
  let child,hits=0;
  const server=http.createServer((request,response)=>{
    if(request.url!=='/'+token&&request.url!=='/'+token+'/other'){response.writeHead(404).end();return;}
    hits++;
    // The version-controlled fixture contains only a fixed plain-text marker.
    const marker=(request.url.endsWith('/other')?fixture.otherWindow:fixture.foreign).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;');
    response.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store'});
    response.end('<!doctype html><meta charset=utf-8><title>Ordinary Office fixture</title><main>'+marker+'</main>');
  });
  try{
    fs.writeFileSync(path.join(root,'fixture-token'),token,{flag:'wx'});
    server.listen(0,'127.0.0.1');await once(server,'listening');
    child=spawn(exe,['--session-self-test','office-browser'],{
      env:{...process.env,LOCALAPPDATA:root,LITERUST_OFFICE_TEST_PARENT:base,LITERUST_OFFICE_TEST_ROOT:root,
        LITERUST_OFFICE_TEST_TOKEN:token,LITERUST_OFFICE_TEST_PORT:String(server.address().port)},
      stdio:['ignore','ignore','pipe'],windowsHide:true
    });
    let stderr='';child.stderr.on('data',data=>{stderr+=data;});
    const timeout=setTimeout(()=>child.kill(),150000);
    const [code]=await once(child,'close').finally(()=>clearTimeout(timeout));
    const log=path.join(root,'results.log');
    const report=fs.existsSync(log)?fs.readFileSync(log,'utf8'):'No Office Browser test log';
    assert.equal(code,0,report+'\n'+stderr);assert.ok(hits>0,'Real loopback fixture never loaded');
    for(const marker of [
      'PASS: real Office service entry, native load/editor input/save IPC',
      'PASS: real service tab switched to unrelated ordinary page/print panel and back',
      'PASS: native Office output rejected wrong preview identity',
      'PASS: actual Office native PDF completion and acknowledgement',
      'PASS: changed page layout invalidated old preview; Office Print shortcut prepared Letter landscape',
      'PASS: real ordinary WebView exported separately',
      'PASS: actual clean preview open IPC blocked native tab close with a saved Office source',
      'PASS: actual reviewed clean copy IPC rejected existing local TXT destination, preserved preview and source',
      'PASS: actual clean Save Copy retry produced exact redacted TXT bytes through native no-clobber path and acknowledged',
      'PASS: explicit Cancel closed clean preview and released native close block',
      'PASS: actual delayed selection completion rejected after switching to unrelated loaded ordinary document',
      'PASS: native fragment preview shows literal selection, exact source URL and UTC capture timestamp',
      'PASS: explicit Cancel discarded only fragment preview',
      'PASS: explicit Add appended one visible literal A9/B9/C9 row and actual native OfficeSheetDirty',
      'PASS: typed Save Copy IPC contains exactly one captured all-text row',
    ]) assert.ok(report.includes(marker),marker+' missing');
    console.log(report.trim());
    const a4=path.join(root,'fixture-print.pdf');
    const letter=path.join(root,'letter-landscape.pdf');
    const normal=path.join(root,'ordinary-print.pdf');
    assert.ok(!fs.existsSync(path.join(root,'rejected.pdf')),'Rejected source unexpectedly exported');
    const verified=execFileSync(python,[path.join(__dirname,'verify-office-acceptance-pdf.py'),a4],{encoding:'utf8'});
    assert.match(verified,/PASS portrait A4/);console.log(verified.trim());
    // Independently parse page geometry and character placement. Margins in
    // points must match the selected mm value, not merely a CSS/UI label.
    const verify=[
      'import json,math,sys,unicodedata',
      'from pypdf import PdfReader',
      'from pathlib import Path',
      'def clean(s): return " ".join(unicodedata.normalize("NFC",s).split())',
      'fixture=json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))',
      'doc=[fixture["title"],*fixture["paragraphs"]]',
      'for filename,width,height,margin in [(sys.argv[2],210/25.4*72,297/25.4*72,15),(sys.argv[3],792,612,23)]:',
      ' pdf=PdfReader(filename,strict=True); assert len(pdf.pages)==1',
      ' p=pdf.pages[0]; assert p.rotation%360==0',
      ' for box in (p.mediabox,p.cropbox): assert abs(float(box.width)-width)<2 and abs(float(box.height)-height)<2, (filename,box)',
      ' coords=[]',
      ' def visitor(text,cm,tm,font,size):',
      '  if text.strip(): coords.append(tm[4]*cm[0]+tm[5]*cm[2]+cm[4]-float(p.cropbox.left))',
      ' text=clean(p.extract_text(visitor_text=visitor) or "")',
      ' pos=0',
      ' for expected in doc: pos=text.index(clean(expected),pos)+len(clean(expected))',
      ' assert all(clean(fixture[k]) not in text for k in ("foreign","otherWindow","stale"))',
      ' assert coords and all(math.isfinite(x) for x in coords) and abs(min(coords)-margin/25.4*72)<3, (filename,coords,margin)',
      ' print("PASS native page geometry "+str(round(width))+"x"+str(round(height))+" pt, "+str(margin)+" mm measured left margin; intended Cyrillic text only")',
      'normal=PdfReader(sys.argv[4],strict=True)',
      'assert len(normal.pages)==1',
      'text=clean(normal.pages[0].extract_text() or "")',
      'assert clean(fixture["foreign"]) in text and all(clean(s) not in text for s in [*doc,fixture["stale"]])',
      'print("PASS ordinary native PDF contained unrelated page and no Office text")',
    ].join('\n');
    console.log(execFileSync(python,['-c',verify,path.join(__dirname,'office-acceptance.fixture.json'),a4,letter,normal],{encoding:'utf8'}).trim());
    const saved=JSON.parse(fs.readFileSync(path.join(root,'fixture.literust-office'),'utf8'));
    assert.equal(saved.format,'literust-office');assert.ok([1,2].includes(saved.version),'Unsupported document envelope version');assert.equal(saved.document.title,fixture.title);
    assert.deepEqual(saved.document.blocks.map(block=>block.runs.map(run=>run.text).join('')),fixture.paragraphs);
    console.log('PASS independently read file produced by actual Office editor and native save');
    // Independent checks of the actual native clean-copy bytes and its
    // separate, untouched input file. All data is a fictional fixture.
    const originalClean=JSON.parse(fs.readFileSync(path.join(root,'clean-original.literust-office'),'utf8'));
    assert.equal(originalClean.format,'literust-office');
    assert.equal(originalClean.document.title,'Чистая копия');
    assert.deepEqual(originalClean.document.blocks.map(b=>b.runs.map(r=>r.text).join('')),[
      'Контакт person@example.invalid','token=dummy-clean-token-71','Оставить фразу MANUAL-ONLY-LOCAL'
    ]);
    const expectedClean='Чистая копия\n\nКонтакт [СКРЫТО]\n\ntoken=[СКРЫТО]\n\nОставить фразу [СКРЫТО]\n\nПроверено вручную';
    const clean=fs.readFileSync(path.join(root,'clean-redacted.txt'));
    assert.deepEqual(clean,Buffer.from(expectedClean,'utf8'));
    for(const hidden of ['person@example.invalid','dummy-clean-token-71','MANUAL-ONLY-LOCAL']) assert.ok(!clean.includes(Buffer.from(hidden)));
    assert.deepEqual(fs.readFileSync(path.join(root,'clean-occupied.txt')),Buffer.from('disposable existing file - do not replace'));
    console.log('PASS independently read exact native redacted TXT, no synthetic sensitive values, distinct original source and occupied destination unchanged');
    if(process.env.LITERUST_OFFICE_BROWSER_TEST_ARTIFACT_DIR){
      const out=fs.realpathSync(process.env.LITERUST_OFFICE_BROWSER_TEST_ARTIFACT_DIR);
      for(const name of ['results.log','fixture-print.pdf','letter-landscape.pdf','ordinary-print.pdf','fixture.literust-office','clean-redacted.txt','clean-original.literust-office','clean-occupied.txt']){
        fs.copyFileSync(path.join(root,name),path.join(out,name),fs.constants.COPYFILE_EXCL);
      }
    }
  }finally{
    if(child&&child.exitCode===null)child.kill();
    server.closeAllConnections();
    if(server.listening)await new Promise(resolve=>server.close(resolve));
    const resolved=fs.realpathSync(root);
    if(path.dirname(resolved)===base&&path.basename(resolved).startsWith('literust-office-fixture-')){
      await fs.promises.rm(resolved,{recursive:true,force:true,maxRetries:15,retryDelay:300});
    }
  }
}
run().catch(e=>{console.error(e);process.exitCode=1});
