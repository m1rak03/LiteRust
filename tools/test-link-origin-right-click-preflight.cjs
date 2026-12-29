'use strict';
const assert=require('node:assert/strict');
const {driverArguments}=require('./test-link-origin-uia-windows.cjs');
const valid={GITHUB_ACTIONS:'true',RUNNER_ENVIRONMENT:'github-hosted',RUNNER_OS:'Windows',GITHUB_REPOSITORY:'m1rak03/LiteRust',L22_RIGHT_CLICK_DIAGNOSTIC:'1',GITHUB_EVENT_NAME:'workflow_dispatch',GITHUB_REF:'refs/heads/dot/0.22.0-navigation'};
const args=['candidate','synthetic-loopback'];
assert.deepEqual(driverArguments(...args,'uia',{},'win32'),args);
assert.deepEqual(driverArguments(...args,'right-click',valid,'win32'),[...args,'--owned-right-click']);
for(const key of Object.keys(valid))assert.throws(()=>driverArguments(...args,'right-click',{...valid,[key]:'other'},'win32'));
for(const ref of ['refs/heads/main','refs/heads/dot/else','refs/tags/v0.22.0','refs/heads/Dot/0.22.0-navigation'])
  assert.throws(()=>driverArguments(...args,'right-click',{...valid,GITHUB_REF:ref},'win32'));
assert.throws(()=>driverArguments(...args,'right-click',valid,'linux'));
assert.throws(()=>driverArguments(...args,'anything-else',valid,'win32'));
console.log('PASS: optional pointer path rejects unverified hosts and unexpected modes, original UIA mode unchanged.');
