'use strict';

// Portable consumer-contract test: no Windows launch, HTTP server or user profile.
const assert = require('node:assert/strict');
const path = require('node:path');
const {spawnSync} = require('node:child_process');

// Invalid opt-ins must fail before resolving an executable or creating a fixture.
const launcher = path.join(__dirname, 'test-split-windows.cjs');
for (const value of ['', '2', 'true', '01', ' 1', '1 ']) {
  const run = spawnSync(process.execPath, [launcher], {
    env: {...process.env, LITERUST_SPLIT_LAB_REPRESENTATIVES: value},
    encoding: 'utf8', timeout: 5000
  });
  assert.equal(run.status, 1, run.stderr);
  assert.match(run.stderr, /Invalid LITERUST_SPLIT_LAB_REPRESENTATIVES/);
}
const {labRepresentativeGate, assertLabRepresentativeReceipts} = require('./test-split-windows.cjs');
assert.equal(labRepresentativeGate(undefined), false);
assert.equal(labRepresentativeGate('0'), false);
assert.equal(labRepresentativeGate('1'), true);
for (const value of [null, 0, 1, '', 'false', '2', '01', '\t1', '1\n']) {
  assert.throws(() => labRepresentativeGate(value), /Invalid LITERUST_SPLIT_LAB_REPRESENTATIVES/);
}

const primary = 'PASS: Lab representatives retain actual toolbar, dock and first live page with cached COM identity';
const peer = 'PASS: Lab representatives retain actual secondary toolbar and dock with no live page despite inherited cache';
const legacy = 'phase 12: true\nPASS: process metrics, edited and pinned tab protection, manual release and scroll restoration\n';
for (const phase of ['split', 'split-private']) {
  // Historical or default run has no new obligation.
  assert.doesNotThrow(() => assertLabRepresentativeReceipts(legacy, phase, false));
  assert.throws(() => assertLabRepresentativeReceipts(legacy, phase, true));
  const expected = phase === 'split' ? [primary,peer] : [primary];
  assert.doesNotThrow(() => assertLabRepresentativeReceipts(legacy + expected.join('\r\n') + '\r\n', phase, true));
  // The native records are emitted only after the entire successful fixture.
  assert.throws(() => assertLabRepresentativeReceipts(expected.join('\n') + '\n' + legacy, phase, true));
  assert.throws(() => assertLabRepresentativeReceipts(legacy + expected.join('\n') + '\nFAIL later phase', phase, true));
  for (const bad of [
    [primary+' extra'], [primary,primary], ['x '+primary], ['PASS: Lab representatives incorrect'],
    phase==='split'?[primary]:[primary,peer],
    phase==='split'?[peer,primary]:[peer],
    [...expected, primary+' extra'],
    [...expected, ...expected],
  ]) assert.throws(() => assertLabRepresentativeReceipts(legacy + bad.join('\n'), phase, true));
}
assert.throws(() => assertLabRepresentativeReceipts(primary, 'unexpected', true));
console.log('PASS: exact opt-in, historical compatibility and ordinary/private Lab representative receipts');
