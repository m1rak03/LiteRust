// Reuse the already-tested content, strict Host/method/path checks and loopback-only bind.
// Two fixed-format stdout records; never log headers, requests, browser/profile data or nonce.
'use strict';
const {fixtureServer} = require('./test-nav-workflows-windows.cjs');
(async () => {
  if (process.argv.length !== 3) throw Error('Expected one fixture nonce');
  const host = await fixtureServer(process.argv[2], 'evidence');
  console.log(host.port);
  const mark = setInterval(() => {
    if (host.hits.length) { clearInterval(mark); console.log('SERVED'); }
  }, 50);
  // The installer gate owns this process and normally stops it promptly.
  setTimeout(async () => { clearInterval(mark); await host.close(); }, 300000).unref();
})().catch(() => { console.error('Candidate loopback fixture failed'); process.exitCode = 1; });
