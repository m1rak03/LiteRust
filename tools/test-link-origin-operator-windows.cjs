'use strict';
// Operator-assisted, normal production executable and event loop. No input
// injection, simulated event receipts, debug port, window messages or page IPC.
const assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), os = require('node:os');
const {once} = require('node:events');
const {createHash,randomBytes} = require('node:crypto');
const {spawn,execFileSync} = require('node:child_process');
const readline = require('node:readline/promises');
const {serve,checkLoads,checkProfile} = require('./link-origin-operator-fixture.cjs');

function fixtureProfile(root) {
  const file = path.join(root,'LiteRustBrowser','browser-data.json');
  assert.equal(fs.realpathSync.native(file),file);
  const st = fs.lstatSync(file);
  assert.ok(st.isFile() && st.size > 15 && st.size <= 8*1024*1024);
  const bytes = fs.readFileSync(file);
  assert.ok(bytes.subarray(0,15).equals(Buffer.from('LiteRustDPAPI1\0')));
  // Only the owned synthetic profile bytes on stdin. Do not let the helper
  // accept any filesystem path, and output only the fields under test.
  const script = `$ErrorActionPreference='Stop'
    Add-Type -AssemblyName System.Security
    $encrypted=[Convert]::FromBase64String([Console]::In.ReadToEnd())
    $plain=[Security.Cryptography.ProtectedData]::Unprotect($encrypted,$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)
    $state=[Text.Encoding]::UTF8.GetString($plain) | ConvertFrom-Json
    $projection=@{tabs=@($state.tabs | ForEach-Object { @{url=$_.url;group=$_.group} });groups=@($state.tab_groups.entries | Where-Object { $null -ne $_ } | ForEach-Object { @{id=$_.id;title=$_.title;color=$_.color} })}
    [Console]::Write((ConvertTo-Json -InputObject $projection -Depth 4 -Compress))`;
  const ps = path.join(process.env.SystemRoot,'System32','WindowsPowerShell','v1.0','powershell.exe');
  return JSON.parse(execFileSync(ps,['-NoLogo','-NoProfile','-NonInteractive','-EncodedCommand',Buffer.from(script,'utf16le').toString('base64')],{
    encoding:'utf8',input:bytes.subarray(15).toString('base64'),windowsHide:true,timeout:12000,maxBuffer:65536
  }));
}

async function run() {
  assert.equal(process.platform,'win32','This acceptance requires real interactive Windows/WebView2');
  assert.ok(process.stdin.isTTY && process.stdout.isTTY,'An attended, interactive console is required');
  assert.equal(process.argv.length,4,'Usage: node tools/test-link-origin-operator-windows.cjs candidate.exe <known build SHA256>');
  const exe = fs.realpathSync.native(process.argv[2]), known = process.argv[3].toLowerCase();
  assert.match(known,/^[a-f0-9]{64}$/);
  const hash = createHash('sha256'); for await(const chunk of fs.createReadStream(exe)) hash.update(chunk);
  assert.equal(hash.digest('hex'),known,'Candidate executable hash differs from build record');
  const parent = fs.realpathSync.native(os.tmpdir()), nonce = randomBytes(16).toString('hex');
  const prefix='literust-l22-'+nonce+'-', root=fs.mkdtempSync(path.join(parent,prefix));
  const title='L22-'+nonce.slice(0,12);
  let host,rl,child,closed,staleOutcome;
  const deadline = AbortSignal.timeout(600000);
  try {
    host=await serve(nonce);
    const env={...process.env};
    for (const k of Object.keys(env)) if (/^WEBVIEW2_|^LITERUST_|^LOCALAPPDATA$/i.test(k)) delete env[k];
    env.LOCALAPPDATA=root;
    child=spawn(exe,['--profile','main','--open-url',host.base+'source','--l22-menu-evidence'],{env,windowsHide:false,stdio:'ignore'});
    closed=once(child,'close'); closed.catch(()=>{});
    await once(child,'spawn');
    rl=readline.createInterface({input:process.stdin,output:process.stdout});
    const wait = async (...choices)=>{
      deadline.throwIfAborted();
      const input = rl.question('When observed, type '+choices.join(' or ')+' in this console (otherwise type FAIL): ',{signal:deadline});
      const response=await Promise.race([input,closed.then(()=>{throw Error('Browser exited before the checkpoint');})]);
      assert.ok(choices.includes(response.trim()),'Operator did not witness the requested action');
      return response.trim();
    };
    console.log('Candidate SHA256 '+known+'; PID '+child.pid+'; use ONLY the fresh candidate window. Do not type fixture URLs, use another browser, or use the generic Create group command.');
    console.log('1. On L22 Start, right-click Dismiss me, verify "Open link as a related tab" / "Открыть ссылку с привязкой к этой странице", then Escape. No new tab. Right-click Stale link, verify the named command is visible and leave the menu open. When the script replaces the document, try the old custom item only if still visible. Otherwise observe dismissal. NEVER select before replacement. L22 Source must be shown and no stale tab may open.');
    staleOutcome=await wait('STALE-DISMISSED','STALE-SELECTION-REJECTED');
    checkLoads(host,['source','replacement']);
    console.log('Observed stale-menu disposition: '+staleOutcome+'; only source and replacement loaded.');
    console.log('2. On L22 Source check plain text, the editable link and framed link: right-click each, custom item must be ABSENT; Escape each time. Left-click Ordinary popup. The popup must open in its own tab. Return to L22 Source via the tab strip.');
    console.log('3. RIGHT-click Related A, select the named custom command (not the built-in Open in new tab). Return to L22 Source, repeat for Related B. Right-click the L22 Popup tab: no related-group action. Right-click the L22 B tab: choose "Сгруппировать вкладки с одной страницы…". Verify the list is exactly L22 A, L22 B in this order, then press Escape. Do not create a group yet.');
    await wait('PREVIEW');
    checkLoads(host); checkProfile(fixtureProfile(root),host.base,null);
    console.log('Verified: stale/dismissed/editable/frame targets were not loaded; ordinary popup and A/B each loaded once; no group persisted.');
    console.log('4. Right-click L22 B again, open the same related-group preview. Confirm exactly L22 A and L22 B. Use group name '+title+' with default blue and submit. Keep all tabs open. Wait until the named group is visible.');
    await wait('CONFIRMED');
    checkLoads(host); checkProfile(fixtureProfile(root),host.base,title);
    console.log('Close ONLY the candidate window normally, keeping all its tabs. Waiting for clean exit.');
    deadline.throwIfAborted();
    const [code,signal] = await Promise.race([closed,new Promise((_,reject)=>deadline.addEventListener('abort',()=>reject(Error('Timed out waiting for normal close')),{once:true}))]);
    assert.equal(code,0); assert.equal(signal,null); checkLoads(host); checkProfile(fixtureProfile(root),host.base,title);

  } finally {
    rl?.close();
    if (child?.pid && child.exitCode===null && child.signalCode===null) {
      child.kill(); await closed;
    }
    if(host) await host.close();
    assert.equal(fs.realpathSync.native(root),root); assert.equal(path.dirname(root),parent); assert.ok(path.basename(root).startsWith(prefix));
    await fs.promises.rm(root,{recursive:true,force:true,maxRetries:10,retryDelay:300});
  }
  console.log('PASS (operator-assisted Windows): named native selections and preview witnessed by operator; independently checked loopback documents, no pre-confirm group and exact persisted A+B membership before/after clean exit. '+staleOutcome+'; EXE SHA256 '+known);
}
module.exports={fixtureProfile};
if(require.main===module)run().catch(e=>{console.error(e.message);process.exitCode=1;});
