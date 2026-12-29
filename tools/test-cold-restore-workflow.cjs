'use strict';
// Portable parser controls. No native process is spawned by this script.
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const {parseColdNativeReceipt}=require('./cold-restore-native-receipt.cjs');
const stage1='ok: cold restore owner Ready and Initialize, active then peer actual controllers';
const stage2='ok: exact active native Home document ready without external resources';
const stage3='ok: exact peer native Home document ready without external resources';
const receipt='COLD_RESTORE tabs=24 pinned=2 parked=1 active=24:1 peer=5:2 next=3 live=2 visible=2 home_receipts=2 owner_ready=1 owner_initialize=1';
const stage4='ok: same two live visible pages, 22 cold current tabs and one parked tab';
const last='PASS cold-restore; owned HTTP documents: 0';
const good=[stage1,stage2,stage3,receipt,stage4,last].join('\r\n')+'\r\n';
assert.equal(parseColdNativeReceipt(good),true);
for (const bad of [
  good.replace(last,'PASS cold-restore'),good.replace(last,last.replace(': 0',': 1')),
  good.replace(stage2+'\r\n'+stage3,stage3+'\r\n'+stage2),
  good.replace(receipt,receipt.replace('next=3','next=4')),
  good.replace(receipt,receipt.replace('active=24:1 peer=5:2','active=24:2 peer=5:1')),
  good.replace(receipt,receipt+'\r\n'+receipt), good.replace(stage1+'\r\n',''),
  'FAIL unexpected\r\n'+good,good+'trailing',good+' '.repeat(32768),null
]) assert.throws(()=>parseColdNativeReceipt(bad));

const wf=fs.readFileSync(path.join(__dirname,'../.github/workflows/performance-lab-native-gate.yml'),'utf8');
assert.ok(wf.includes('id: native-cold-restore'),'separate cold restore step missing');
assert.ok(wf.includes("steps.native-split.outcome == 'success' && steps.native-lab-many.outcome == 'success'"),'preceding native gates not explicitly required');
assert.ok(wf.indexOf('id: native-lab-many')<wf.indexOf('id: native-cold-restore'));
assert.ok(wf.includes('tools/test-nav-workflows-windows.cjs') && wf.includes("'cold-restore'"));
assert.ok(wf.includes('name: cold-restore-native-'));
assert.ok(wf.includes('cold-restore-evidence/native.log'));
console.log('PASS isolated cold restore workflow and strict zero-request log parser (synthetic only)');
