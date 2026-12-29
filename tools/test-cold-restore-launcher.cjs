'use strict';
// Portable launch seam only: deliberately never starts the native application.
const assert = require('node:assert/strict');
const { fixtureServer, phasesFor, verifyColdReceipt } = require('./test-nav-workflows-windows.cjs');

(async () => {
  assert.deepEqual(phasesFor('cold-restore'), ['cold-restore']);
  assert.ok(!phasesFor('all').includes('cold-restore'));
  assert.deepEqual(phasesFor('performance-lab'), ['performance-lab']);
  assert.deepEqual(phasesFor('performance-lab-many'), ['performance-lab-many']);
  const receipt = 'COLD_RESTORE tabs=24 pinned=2 parked=1 active=24:1 peer=5:2 next=3 live=2 visible=2 home_receipts=2 owner_ready=1 owner_initialize=1';
  const before = [
    'ok: cold restore owner Ready and Initialize, active then peer actual controllers',
    'ok: exact active native Home document ready without external resources',
    'ok: exact peer native Home document ready without external resources'
  ];
  const after = ['ok: same two live visible pages, 22 cold current tabs and one parked tab', 'PASS cold-restore'];
  const log = r => [...before, r, ...after].join('\r\n');
  verifyColdReceipt(log(receipt));
  for (const wrong of [
    '', receipt + '\n' + receipt, receipt.replace('active=24:1 peer=5:2','active=24:2 peer=5:1'),
    receipt.replace('next=3','next=4'), receipt.replace('live=2','live=3'), receipt.replace('parked=1','parked=0'),
    receipt.replace('visible=2','visible=1'), receipt.replace('home_receipts=2','home_receipts=1')
  ]) assert.throws(() => verifyColdReceipt(log(wrong)));
  assert.throws(() => verifyColdReceipt(log(receipt).replace(before[1]+'\r\n'+before[2], before[2]+'\r\n'+before[1])));
  assert.throws(() => verifyColdReceipt(log(receipt).replace(before[0]+'\r\n','')));
  const nonce = 'ab'.repeat(16);
  const server = await fixtureServer(nonce, 'cold-restore');
  try {
    assert.deepEqual(server.hits, []);
    const host = 'http://127.0.0.1:' + server.port;
    for (const [route, method] of [['/' + nonce + '/unused', 'GET'], ['/favicon.ico', 'GET'], ['/wrong', 'POST']]) {
      assert.equal((await fetch(host + route, { method })).status, 404);
    }
    // Every unexpected request is fatal to the native parent's zero-hit check.
    assert.deepEqual(server.hits, ['unexpected', 'unexpected', 'unexpected']);
  } finally {
    await server.close();
  }
  console.log('PASS isolated cold restore selector and owned deny-all transport only');
})().catch(e => { console.error(e); process.exitCode = 1; });
