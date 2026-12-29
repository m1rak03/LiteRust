const { spawn } = require('node:child_process');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { once } = require('node:events');

// Unset and exact 0 preserve every historical/default requirement. The
// preview gate opts in to exact native receipts without changing old runs.
function labRepresentativeGate(value) {
  if (value === undefined || value === '0') return false;
  if (value === '1') return true;
  throw new Error('Invalid LITERUST_SPLIT_LAB_REPRESENTATIVES');
}
function assertLabRepresentativeReceipts(report, phase, enabled) {
  if (!enabled) return;
  assert(['split', 'split-private'].includes(phase), 'Unexpected representative fixture phase');
  const expected = ['PASS: Lab representatives retain actual toolbar, dock and first live page with cached COM identity'];
  if (phase === 'split') expected.push('PASS: Lab representatives retain actual secondary toolbar and dock with no live page despite inherited cache');
  const lines = report.split(/\r?\n/);
  if (lines.at(-1) === '') lines.pop();
  const observed = lines.filter(line => line.startsWith('PASS: Lab representatives'));
  assert.deepEqual(observed, expected, 'Missing or ambiguous Lab representative receipts in ' + phase);
  assert.deepEqual(lines.slice(-expected.length), expected, 'Lab representative receipts must terminate ' + phase);
}

async function run() {
  const checkLab = labRepresentativeGate(process.env.LITERUST_SPLIT_LAB_REPRESENTATIVES);
  if (checkLab) assert.equal(process.platform, 'win32', 'Real Windows/WebView2 required for Lab representatives');
  const executable = fs.realpathSync(process.argv[2]);
  const temp = fs.realpathSync(process.env.LITERUST_TEST_TEMP || os.tmpdir());
  const firstPage = fs.readFileSync(path.join(__dirname, 'split-first.fixture.html'));
  const root = fs.mkdtempSync(path.join(temp, 'literust-split-'));
  const server = http.createServer((request, response) => {
    const pages = { '/one': 'First', '/two': 'Second', '/three': 'Changed' };
    const title = pages[request.url];
    if (!title) { response.writeHead(404).end(); return; }
    response.writeHead(200, { 'Content-Type': 'text/html', 'Cache-Control': 'no-store' });
    response.end(request.url === '/one' ? firstPage : '<!doctype html><title>'+title+'</title><main style="height:5000px">'+title+'</main>');
  });
  try {
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    for (const phase of ['split', 'split-private']) {
      const fixture = path.join(root, phase);
      fs.mkdirSync(fixture);
      let stderr = '';
      const child = spawn(executable, ['--session-self-test', phase], {
        env: {
          ...process.env, LOCALAPPDATA: fixture, LITERUST_SESSION_TEST_ROOT: fixture,
          LITERUST_SPLIT_TEST_PORT: String(server.address().port),
        },
        stdio: ['ignore', 'ignore', 'pipe'], windowsHide: true,
      });
      child.stderr.on('data', data => { stderr += data; });
      const timeout = setTimeout(() => child.kill(), 55000);
      try {
        const [exitCode] = await once(child, 'close');
        const reportPath = path.join(fixture, 'results.log');
        const report = fs.existsSync(reportPath) ? fs.readFileSync(reportPath, 'utf8') : 'No test report';
        assert.equal(exitCode, 0, report + '\n' + stderr);
        const pdf = fs.readFileSync(path.join(fixture, 'fixture-print.pdf'));
        assert.equal(pdf.toString('ascii', 0, 5), '%PDF-');
        const boxes = [...pdf.toString('latin1').matchAll(/\/MediaBox\s*\[\s*0\s+0\s+([\d.]+)\s+([\d.]+)\s*\]/g)];
        assert(boxes.length > 0 && boxes.every(([,w,h]) => Math.abs(w-842)<2 && Math.abs(h-595)<2), 'Expected landscape A4 pages');
        if (process.env.LITERUST_PDF_TEST_PYTHON) {
          require('node:child_process').execFileSync(process.env.LITERUST_PDF_TEST_PYTHON, [
            '-c', 'import sys; from pypdf import PdfReader; pages=PdfReader(sys.argv[1]).pages; text=pages[0].extract_text(); assert all(s in text for s in ("First", "LiteRust header", "LiteRust footer")), repr(text)',
            path.join(fixture, 'fixture-print.pdf')
          ]);
        }
        assert.match(report, /PASS: Settings reuse, switch, closure and home WebView retention on recolor/);
        assert.match(report, /PASS: separate native WebViews/);
        assert.match(report, /PASS: service tabs never appear in Split View; direct selection and Back\/Forward retain standalone tab identity/);
        assert.match(report, /PASS: clearing History refreshes the unfocused Split pane and preserves the peer site/);
        assert.match(report, /PASS: customization preserves visible Split and background home drafts/);
        assert.match(report, /PASS: stale Home commands cannot mutate the current document/);
        assert.match(report, /PASS: current Home links open Appearance and Accounts; queued links cannot change the replacement tab or document/);
        assert.match(report, /PASS: a parked print or download blocks last-tab close without losing the current tab/);
        assert.match(report, /PASS: workspace switching retained the original WebViews/);
        assert.match(report, /PASS: note editing and page links, native selection capture, and native Save As HTML/);
        assert.match(report, /PASS: stale translation selection and delayed reply rejected after reload of the same WebView/);
        assert.match(report, /PASS: print source rejects foreign window and service tab, PDF signature and failed export recovery verified/);
        assert.match(report, /PASS: process metrics, edited and pinned tab protection, manual release and scroll restoration/);
        assert.match(report, /PASS: real WebView2 background policy, protected tabs and continued page scripts/);
        assert.match(report, /PASS: diagnostic report, private log isolation and exact preview export/);
        if (phase === 'split') assert.match(report, /PASS: VPN route changes are refused before vault write or restart while another window downloads or prints/);
        assertLabRepresentativeReceipts(report, phase, checkLab);
        console.log(phase + '\n' + report.trimEnd());
      } finally {
        clearTimeout(timeout);
        if (child.exitCode === null) child.kill();
      }
    }
  } finally {
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
    const resolved = fs.realpathSync(root);
    if (path.dirname(resolved) === temp && path.basename(resolved).startsWith('literust-split-')) {
      await fs.promises.rm(resolved, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
    }
  }
}

module.exports = {labRepresentativeGate, assertLabRepresentativeReceipts};
if (require.main === module) run().catch(error => { console.error(error); process.exitCode = 1; });
