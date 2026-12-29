'use strict';
// Synthetic parser & environment controls, no native/browser spawn.
const assert=require('node:assert/strict');
const {verifyReceipt,eligibleEnvironment,fixtureEnv}=require('./test-owned-download-control-native.cjs');
const env={GITHUB_ACTIONS:'true',RUNNER_ENVIRONMENT:'github-hosted',RUNNER_OS:'Windows',RUNNER_ARCH:'X64',GITHUB_REPOSITORY:'m1rak03/LiteRust',GITHUB_REF:'refs/heads/dot/0.23-performance-preview',GITHUB_EVENT_NAME:'push',LITERUST_DOWNLOAD_CONTROL_GATE:'1'};
assert(eligibleEnvironment(env));assert(eligibleEnvironment({...env,GITHUB_EVENT_NAME:'workflow_dispatch'}));
for(const k of Object.keys(env))assert(!eligibleEnvironment({...env,[k]:'wrong'}));
const override={LocalAppData:'outside',webview2_user_data_folder:'outside',LITERUST_SESSION_TEST_ROOT:'outside',LITERUST_TEST_TEMP:'outside',https_proxy:'outside',ALL_PROXY:'outside',No_Proxy:'outside',NODE_OPTIONS:'outside',node_path:'outside'};
const parent={...env,...override,UNCHANGED:'keep'},expected={...env};
delete expected.LITERUST_DOWNLOAD_CONTROL_GATE;
assert.deepEqual(fixtureEnv(parent,'owned-temp'),{...expected,UNCHANGED:'keep',LOCALAPPDATA:'owned-temp',LITERUST_TEST_TEMP:'owned-temp'});
assert.equal(parent.LocalAppData,'outside');

const lines=[
 'phase 0: true',
 'transition: 1 Paused DownloadProgress { received: 0, total: None, can_pause: false, can_resume: true, can_cancel: true }, reason=Some(40)',
 'phase 1: true',
 'transition: 1 Running DownloadProgress { received: 0, total: Some(8388608), can_pause: true, can_resume: false, can_cancel: true }, reason=Some(0)',
 'phase 2: true',
 'transition: 1 Completed DownloadProgress { received: 8388608, total: Some(8388608), can_pause: false, can_resume: false, can_cancel: false }, reason=None',
 'completed: active=0, retained=false, received=8388608, total=Some(8388608), file=true',
 'phase 3: true',
 'phase 4: true',
 'transition: 2 Cancelled DownloadProgress { received: 1, total: Some(8388608), can_pause: false, can_resume: false, can_cancel: false }, reason=None',
 'phase 5: true',
 'PASS: native byte progress events reach the manager without polling',
 'PASS: native pause, resume, completion, cancellation and callback cleanup'
];
const report=lines.join('\r\n')+'\r\n';
assert(verifyReceipt(report));assert(verifyReceipt(lines.join('\n')));
// Nonterminal getters may fail (None); unknown native signed enum values are
// still bounded to i32. Terminal reasons must be None after manager cleanup.
assert(verifyReceipt(report.replace('reason=Some(40)','reason=None').replace('reason=Some(0)','reason=None')));
assert(verifyReceipt(report.replace('reason=Some(40)','reason=Some(-2147483648)').replace('reason=Some(0)','reason=Some(2147483647)')));
for(const text of [
 '', report.replace('phase 1: true','phase 1: false'),report.replace('phase 3: true\r\n',''),
 report.replace('transition: 1 Running','transition: 3 Running'), report.replace('transition: 2 Cancelled','transition: 1 Cancelled'),
 report.replace('can_resume: true','can_resume: false'),report.replace('Completed DownloadProgress { received: 8388608','Completed DownloadProgress { received: 10'),
 report.replace('active=0','active=1'),report.replace('file=true','file=false'),report.replace('retained=false','retained=true'),
 report.replace(lines[11]+'\r\n',''),report.replace(lines[12],'PASS'),
 [lines[1],lines[0],...lines.slice(2)].join('\n'), report+'unexpected', 'x'.repeat(32769),
 report.replace('transition: 1 Running','transition: 18446744073709551616 Running'),
 report.replace('received: 0','received: -1'),
 report.replace(lines[5],lines[5].replace('reason=None','reason=Some(0)')),
 report.replace(lines[9],lines[9].replace('reason=None','reason=Some(1)')),
 report.replace('reason=Some(40)','reason=Some(2147483648)'),
 report.replace('reason=Some(40)','reason=Some(-2147483649)'),
 report.replace('reason=Some(40)','reason=Some(040)')
])assert.throws(()=>verifyReceipt(text));
console.log('PASS strict hosted guard, isolated environment and complete bounded native download receipt parser (synthetic only)');
