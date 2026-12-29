'use strict';
// Opt-in real Windows acceptance is separate from default workloads.
const assert = require('node:assert/strict');
const {phasesFor} = require('./test-nav-workflows-windows.cjs');
assert.deepEqual(phasesFor('performance-lab'),['performance-lab']);
assert(!phasesFor().includes('performance-lab'));
console.log('Native lab workload must be explicitly selected: PASS');
