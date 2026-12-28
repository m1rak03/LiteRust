// One production-process run, two WebView2 windows. No public origin, shared
// WebView profile, remote debugging port, OS-wide automation or fixed sleeps.
'use strict';
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { randomBytes } = require('node:crypto');
const { once } = require('node:events');
const fs = require('node:fs'), http = require('node:http'), os = require('node:os'), path = require('node:path');
const routes = ['a','b','c','d','fresh'];
async function serve(nonce) {
  const hits = [];
  const server = http.createServer((req,res) => {
    const prefix = '/' + nonce + '/';
    const route = req.url.startsWith(prefix) && req.url.slice(prefix.length);
    if (req.method !== 'GET' || !routes.includes(route)) { res.writeHead(404).end(); return; }
    hits.push(route);
    res.writeHead(200, {'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store','Content-Security-Policy':"default-src 'none'; base-uri 'none'"});
    res.end('<!doctype html><title>' + route.toUpperCase() + '</title><main>' + route + '</main>');
  });
  server.listen(0,'127.0.0.1'); await once(server,'listening');
  return {port: server.address().port, hits, close: async () => {const p=once(server,'close'); server.close(); server.closeAllConnections(); await p;}};
}
async function run() {
  if (process.platform !== 'win32') throw Error('Windows/WebView2 required');
  const exe = fs.realpathSync(process.argv[2]);
  const parent = fs.realpathSync(process.env.RUNNER_TEMP || os.tmpdir());
  const root = fs.mkdtempSync(path.join(parent, 'literust-history-cross-'));
  const nonce = randomBytes(16).toString('hex');
  try {
    const host = await serve(nonce);
    try {
      const env = {...process.env, LOCALAPPDATA:root, LITERUST_SESSION_TEST_ROOT:root,
        LITERUST_HISTORY_TREE_PORT:String(host.port), LITERUST_HISTORY_TREE_NONCE:nonce};
      for(const k of Object.keys(env)) if(/^WEBVIEW2_/i.test(k)) delete env[k];
      const child = spawn(exe,['--session-self-test','history-cross-window'],{env,stdio:['ignore','ignore','pipe'],windowsHide:true});
      let stderr = ''; child.stderr.on('data',buf=>{stderr=(stderr+buf).slice(-4000);});
      const timer = setTimeout(()=>child.kill(),120000);
      let code; try { [code]=await once(child,'close'); } finally { clearTimeout(timer); }
      const report = path.join(root,'results.log');
      const log = fs.existsSync(report) ? fs.readFileSync(report,'utf8') : 'No fixture report';
      assert.equal(code,0,log + '\n' + stderr.replaceAll(nonce,'<fixture>'));
      assert.ok(log.includes('PASS: two-window clear, stale B click rejected, fresh visit kept a new root'),log);
      assert.deepEqual(host.hits,routes,'Unexpected missing or repeated network navigation');
      console.log(log.trimEnd(),'\nExact five loopback document requests, no stale replay.');
    } finally { await host.close(); }
  } finally {
    const actual=fs.realpathSync(root);
    if (actual!==root || path.dirname(actual)!==parent || !/^literust-history-cross-[a-z0-9]{6}$/i.test(path.basename(actual))) throw Error('Refusing unexpected fixture cleanup');
    await fs.promises.rm(actual,{recursive:true,force:true,maxRetries:10,retryDelay:300});
  }
}
module.exports = { serve };
if(require.main===module)run().catch(e=>{console.error(e);process.exitCode=1;});
