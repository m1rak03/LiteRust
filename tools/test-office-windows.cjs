'use strict';
const assert = require('node:assert/strict');
const { spawn, execFileSync } = require('node:child_process');
const { randomBytes } = require('node:crypto');
const { once } = require('node:events');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const fixture = require('./office-acceptance.fixture.json');

async function run() {
  assert.equal(process.platform, 'win32', 'This is a real Windows/WebView2 test, not a Chromium substitute');
  assert.equal(process.argv.length, 3, 'Usage: node tools/test-office-windows.cjs path/to/literust-browser.exe');
  const executable = fs.realpathSync(process.argv[2]);
  const python = process.env.LITERUST_PDF_TEST_PYTHON || 'python';
  // Require the PDF reader. A missing parser must not silently turn this into a magic-byte test.
  execFileSync(python, ['-c','import pypdf']);
  const base = fs.realpathSync(process.env.RUNNER_TEMP || process.env.LITERUST_TEST_TEMP || os.tmpdir());
  const root = fs.mkdtempSync(path.join(base, 'literust-office-fixture-'));
  const token = randomBytes(16).toString('hex');
  let child;
  try {
    fs.writeFileSync(path.join(root,'fixture-token'),token,{flag:'wx'});
    child = spawn(executable,['--session-self-test','office'],{
      env:{...process.env,LOCALAPPDATA:root,LITERUST_OFFICE_TEST_PARENT:base,
        LITERUST_OFFICE_TEST_ROOT:root,LITERUST_OFFICE_TEST_TOKEN:token},
      stdio:['ignore','ignore','pipe'],windowsHide:true,
    });
    let stderr = '';
    child.stderr.on('data',data=>{stderr+=data;});
    const timeout = setTimeout(()=>child.kill(),75000);
    const [exitCode] = await once(child,'close').finally(()=>clearTimeout(timeout));
    const reportPath = path.join(root,'results.log');
    const report = fs.existsSync(reportPath) ? fs.readFileSync(reportPath,'utf8') : 'No native Office report';
    assert.equal(exitCode,0,report+'\n'+stderr);
    for (const line of [
      'PASS: native-path typed document save/reopen and stale or foreign revision rejection',
      'PASS: dedicated WebView2 preview retained exact Cyrillic content after distinct ordinary-view navigation',
      'PASS: Office PrintToPdf rejected bad target and successfully retried with released busy state',
      'PASS: ordinary PrintToPdf completed separately',
    ]) assert.ok(report.includes(line),line+' missing');
    const officePath = path.join(root,'fixture-print.pdf');
    console.log(report.trimEnd());
    const verified = execFileSync(python,[path.join(__dirname,'verify-office-acceptance-pdf.py'),officePath],{encoding:'utf8'});
    assert.match(verified,/PASS portrait A4/);
    console.log(verified.trimEnd());
    // Prove that ordinary output is the actual unrelated document, not a
    // duplicated copy of the Office PDF. Normal Ctrl+P routing is a separate
    // Browser-service acceptance gate.
    execFileSync(python,['-c',[
      'import sys,unicodedata',
      'from pypdf import PdfReader',
      'pdf=PdfReader(sys.argv[1], strict=True)',
      'assert len(pdf.pages)==1',
      'text=" ".join(unicodedata.normalize("NFC",pdf.pages[0].extract_text() or "").split())',
      'assert sys.argv[2] in text and all(marker not in text for marker in sys.argv[3:])',
    ].join('\n'),path.join(root,'ordinary-print.pdf'),fixture.foreign,fixture.title,...fixture.paragraphs,fixture.stale]);
    console.log('PASS: ordinary native PDF contains only its own fixture marker, no Office text');
    const actual = JSON.parse(fs.readFileSync(path.join(root,'fixture.literust-office'),'utf8'));
    assert.equal(actual.format,'literust-office');
    assert.equal(actual.version,1);
    assert.equal(actual.document.title,fixture.title);
    assert.deepEqual(actual.document.blocks.map(b=>b.runs.map(r=>r.text).join('')),fixture.paragraphs);
    console.log('PASS: independently read saved Office v1 file');
    if(process.env.LITERUST_OFFICE_TEST_ARTIFACT_DIR) {
      const out=fs.realpathSync(process.env.LITERUST_OFFICE_TEST_ARTIFACT_DIR);
      for(const name of ['results.log','fixture-print.pdf','ordinary-print.pdf','fixture.literust-office']) {
        fs.copyFileSync(path.join(root,name),path.join(out,name),fs.constants.COPYFILE_EXCL);
      }
    }
  } finally {
    if(child && child.exitCode===null) child.kill();
    const actual=fs.realpathSync(root);
    if(path.dirname(actual)===base && path.basename(actual).startsWith('literust-office-fixture-')) {
      await fs.promises.rm(actual,{recursive:true,force:true,maxRetries:15,retryDelay:300});
    }
  }
}
run().catch(error=>{console.error(error);process.exitCode=1});
