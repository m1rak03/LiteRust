// CLI: node tools/test-history-tree-windows.cjs <exact candidate exe>
// A private ephemeral origin and a fresh profile for every native run.
'use strict';
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { randomBytes } = require('node:crypto');
const { once } = require('node:events');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');

async function fixtureServer(root, nonce) {
  const hits = [], timers = new Set(), prefix = '/' + nonce + '/';
  let outcome = null, successorBeforeRelease = false;
  const server = http.createServer((req, res) => {
    const page = req.url.startsWith(prefix) && req.url.slice(prefix.length);
    if (req.method !== 'GET' || !['a','b','c','d','redirect','slow'].includes(page)) {
      res.writeHead(404).end(); return;
    }
    hits.push(page);
    if (page === 'c' && hits.includes('slow') && !fs.existsSync(path.join(root,'release'))) successorBeforeRelease = true;
    if (page === 'redirect') {
      res.writeHead(302, { Location:prefix + 'c', 'Cache-Control':'no-store' }).end(); return;
    }
    const finish = () => {
      res.writeHead(200, { 'Content-Type':'text/html; charset=UTF-8', 'Cache-Control':'no-store',
        'Content-Security-Policy':"default-src 'none'; base-uri 'none'" });
      res.end('<!doctype html><title>' + page.toUpperCase() + '</title><main id="section">' + page + '</main>');
    };
    if (page !== 'slow') { finish(); return; }
    // No sleep can release this document. The native harness must finish its
    // clear/off/on command while this very HTTP response is pending.
    fs.writeFileSync(path.join(root, 'received'), nonce);
    const timer = setInterval(() => {
      try { if (fs.readFileSync(path.join(root, 'release'), 'utf8') !== nonce) return; }
      catch (e) { if (e.code === 'ENOENT') return; res.destroy(e); return; }
      clearInterval(timer); timers.delete(timer); finish();
    }, 25);
    timers.add(timer);
    res.on('close', () => {
      clearInterval(timer); timers.delete(timer);
      outcome = res.writableFinished ? 'sent' : 'cancelled';
      fs.writeFileSync(path.join(root, 'slow-settled'), nonce + ':' + outcome);
    });
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return { port:server.address().port, hits, get outcome() { return outcome; },
    get successorBeforeRelease() { return successorBeforeRelease; }, async close() {
    for (const timer of timers) clearInterval(timer);
    const closed = new Promise(resolve => server.close(resolve));
    server.closeAllConnections(); await closed;
  }};
}

async function run() {
  if (process.platform !== 'win32') throw new Error('Native Windows/WebView2 required');
  const exe = fs.realpathSync(process.argv[2]);
  const parent = fs.realpathSync(process.env.RUNNER_TEMP || os.tmpdir());
  const base = fs.mkdtempSync(path.join(parent, 'literust-history-tree-'));
  try {
    for (const phase of ['branch','clear','off','overlap','hash']) {
      const root = path.join(base, phase);
      fs.mkdirSync(root);
      const nonce = randomBytes(16).toString('hex');
      const host = await fixtureServer(root, nonce);
      try {
        const env = { ...process.env, RUST_BACKTRACE:"1", LOCALAPPDATA:root, LITERUST_SESSION_TEST_ROOT:root,
          LITERUST_HISTORY_TREE_PHASE:phase, LITERUST_HISTORY_TREE_NONCE:nonce,
          LITERUST_HISTORY_TREE_PORT:String(host.port), LITERUST_HISTORY_TREE_PARENT:parent };
        for (const key of Object.keys(env)) if (/^WEBVIEW2_/i.test(key)) delete env[key];
        const child = spawn(exe, ['--session-self-test','history-tree'],
          { env, stdio:['ignore','ignore','pipe'], windowsHide:true });
        let stderr = '';
        child.stderr.on('data', chunk => { stderr = (stderr + chunk).slice(-12000); });
        const timer = setTimeout(() => child.kill(), 105000);
        let exit;
        try { [exit] = await once(child, 'close'); } finally { clearTimeout(timer); }
        const file = path.join(root, 'results.log');
        const log = fs.existsSync(file) ? fs.readFileSync(file,'utf8') : 'No native report';
        assert.equal(exit, 0, 'Phase: ' + phase + '; owned HTTP routes: ' + JSON.stringify(host.hits) + '\n' + log + '\n' + stderr);
        assert.ok(log.includes('PASS: ' + phase + ' verified'), log);
        const expected = {branch:['a','b','redirect','c','d'], clear:['a','slow','d'], off:['a','slow','d'],
          overlap:['a','slow','c','d'], hash:['a','b','c']}[phase];
        for (const page of expected) assert.ok(host.hits.includes(page), 'Missing HTTP request: ' + page);
        if (['clear','off','overlap'].includes(phase)) assert.equal(host.hits.filter(p => p === 'slow').length, 1);
        if (['clear','off'].includes(phase)) assert.equal(host.outcome, 'sent', 'Late document was not actually served');
        if (phase === 'overlap') {
          assert.ok(host.successorBeforeRelease, 'Successor request did not precede release of the held response');
          assert.ok(['sent','cancelled'].includes(host.outcome), 'Superseded response did not settle');
          console.log('Original held HTTP response: ' + host.outcome);
        }
        if (phase === 'hash') assert.deepEqual(host.hits, expected, 'Hash changed documents or requested unexpected pages');
        console.log(log.trimEnd());
      } finally { await host.close(); }
    }
  } finally {
    const real = fs.realpathSync(base);
    if (real !== base || path.dirname(real) !== parent || !path.basename(real).startsWith('literust-history-tree-'))
      throw new Error('Refusing to remove an unexpected fixture directory');
    await fs.promises.rm(real, { recursive:true, force:true, maxRetries:10, retryDelay:300 });
  }
}

module.exports = { fixtureServer };
if (require.main === module) run().catch(e => { console.error(e); process.exitCode = 1; });
