'use strict';
// Server contract only, never evidence about a Windows/WebView2 navigation.
const assert = require('node:assert/strict');
const { randomBytes } = require('node:crypto');
const fs = require('node:fs/promises');
const { get } = require('node:http');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const { fixtureServer } = require('./test-history-tree-windows.cjs');

test('reloading A serves a different document marker; failure aborts before headers', async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'literust-loopback-'));
  const nonce = randomBytes(16).toString('hex');
  const host = await fixtureServer(root, nonce);
  const read = suffix => new Promise((resolve, reject) => {
    const req = get({ host: '127.0.0.1', port: host.port, path: '/' + nonce + '/' + suffix, agent: false }, res => {
      let body = '';
      res.on('data', chunk => { body += chunk; });
      res.on('end', () => resolve([res.statusCode, body]));
      res.on('error', reject);
    });
    req.on('error', reject);
  });
  try {
    for (const n of [1, 2]) {
      const [status, body] = await read('a');
      assert.equal(status, 200);
      assert.ok(body.includes('data-response="' + n + '"'), 'response marker must prove a fresh request');
    }
    await assert.rejects(read('failed'), { code: 'ECONNRESET' });
    assert.deepEqual(host.hits, ['a','a','failed']);
    assert.equal(host.spaRequests, 0);
    assert.deepEqual(await read('spa-push'), [404, '']);
    assert.deepEqual(await read('spa-replace'), [404, '']);
    assert.equal(host.spaRequests, 2);
    assert.deepEqual(host.hits, ['a','a','failed']);
  } finally {
    await host.close();
    await fs.rm(root, { recursive: true });
  }
});
