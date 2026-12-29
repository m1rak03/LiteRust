'use strict';
const assert=require('node:assert/strict');
const {PASS,hosted,validateReceipt,checkRequests,parseBuildHashes,fixtureEnv}=require('./test-native-hint-transition-windows.cjs');
const env={GITHUB_ACTIONS:'true',RUNNER_ENVIRONMENT:'github-hosted',RUNNER_OS:'Windows',RUNNER_ARCH:'X64',GITHUB_REPOSITORY:'m1rak03/LiteRust',GITHUB_REF:'refs/heads/dot/0.23-performance-preview'};
assert(hosted(env));for(const k of Object.keys(env))assert(!hosted({...env,[k]:'wrong'}));
validateReceipt(PASS.join('\r\n')+'\r\n');
for(const bad of ['',PASS.slice(0,-1).join('\n'),[...PASS,PASS.at(-1)].join('\n'),[...PASS].reverse().join('\n'),PASS.join('\n')+'\nother','x'.repeat(4097)])assert.throws(()=>validateReceipt(bad));
checkRequests(1,0);for(const [n,m] of [[0,0],[2,0],[1,1]])assert.throws(()=>checkRequests(n,m));
const hashes=['a'.repeat(64),'b'.repeat(64)],names=['literust-browser.exe','WebView2Loader.dll'];
const rows=names.map((n,i)=>'Algorithm : SHA256\r\nHash      : '+hashes[i]+'\r\nPath      : D:\\a\\LiteRust\\target\\release\\'+n);
const text=rows.join('\r\n\r\n');
assert.deepEqual(parseBuildHashes(text).map(r=>r.hash),hashes);
for(const bad of [rows[0],rows.slice().reverse().join('\n\n'),text.replace('SHA256','MD5'),text.replace(hashes[0],'aa'),text+'\nHash : '+hashes[0],text.replace(names[1],'other.dll'),'x'.repeat(32769)])assert.throws(()=>parseBuildHashes(bad));
const overrides={webview2_USER_DATA_FOLDER:'outside',WebView2_Additional_Browser_Arguments:'outside',literust_hint_gate:'wrong',LITERUST_SESSION_TEST_ROOT:'outside',LocalAppData:'outside',HTTPS_PROXY:'outside',http_proxy:'outside',No_Proxy:'outside',ALL_PROXY:'outside',ftp_PROXY:'outside'};
const parent={...env,...overrides,OTHER:'keep'};
assert.deepEqual(fixtureEnv(parent,'owned-temp',80),{...env,OTHER:'keep',LOCALAPPDATA:'owned-temp',LITERUST_SESSION_TEST_ROOT:'owned-temp',LITERUST_HINT_PORT:'80',LITERUST_HINT_GATE:'1'});
assert.equal(parent.LocalAppData,'outside');
console.log('PASS exact hosted guard, bounded receipts/order/request counts and original build/loader hash pairs');

// A failed child must retain only an allowlisted diagnostic and exact receipt
// prefix. A diagnostic can never satisfy the original success receipt parser.
const {parseFailureProgress}=require('./test-native-hint-transition-windows.cjs');
const changed='FAIL_HINT_STAMP stage=3 role=pinned cause=navigation-serial';
assert.equal(parseFailureProgress(''), 'prefix_rows=0');
for(let n=0;n<=PASS.length;n++){
  const text=PASS.slice(0,n).join('\r\n')+(n?'\r\n':'');
  assert.equal(parseFailureProgress(text),'prefix_rows='+n);
}
const prefix=PASS.slice(0,3).join('\r\n')+'\r\n';
assert.equal(parseFailureProgress(prefix+changed+'\r\n'),'prefix_rows=3 stage=3 role=pinned cause=navigation-serial');
for(const cause of ['missing-controller','identity-read','controller-identity','generation','navigation-serial','loading']){
  assert.equal(parseFailureProgress(PASS[0]+'\nFAIL_HINT_STAMP stage=1 role=target cause='+cause+'\n'),'prefix_rows=1 stage=1 role=target cause='+cause);
}
for(const bad of [
  PASS[1], PASS[0]+'\n'+PASS[2], prefix+changed.replace('stage=3','stage=4'),
  prefix+changed.replace('role=pinned','role=loopback'),prefix+changed.replace('cause=navigation-serial','cause=raw-value'),
  prefix+changed+'\n'+changed,prefix+changed+'\nraw value',
  PASS[0]+'\nFAIL_HINT_STAMP stage=1 role=pinned cause=loading',
  'FAIL_HINT_STAMP stage=0 role=target cause=loading',PASS.join('\n')+'\nFAIL_HINT_STAMP stage=6 role=target cause=loading',
  'x'.repeat(4097)
])assert.throws(()=>parseFailureProgress(bad));
for(const bad of [changed,prefix+changed,PASS.join('\n')+'\n'+changed])assert.throws(()=>validateReceipt(bad));
console.log('PASS exact bounded failed-prefix diagnostics; never a positive native receipt');
