'use strict';
// Bounded terminal-log parser; accepting a synthetic test string alone does
// NOT establish a Windows runtime measurement. The hosted job runs the owned
// native executable and verifies its exit and exact source separately.
const assert=require('node:assert/strict'),fs=require('node:fs');
const {verifyColdReceipt}=require('./test-nav-workflows-windows.cjs');
const MAX=32768;
function parseColdNativeReceipt(log){
  assert.equal(typeof log,'string','Missing cold restore report');
  assert(Buffer.byteLength(log,'utf8')<=MAX,'Oversized cold restore report');
  const lines=log.trimEnd().split(/\r?\n/);
  assert.equal(lines.pop(),'PASS cold-restore; owned HTTP documents: 0','Wrong terminal cold restore request count');
  lines.push('PASS cold-restore');
  verifyColdReceipt(lines.join('\n'));
  return true;
}
module.exports={parseColdNativeReceipt};
if(require.main===module){
  assert.equal(process.argv.length,3,'Expected one owned cold restore log file');
  const file=process.argv[2],stat=fs.lstatSync(file);
  assert(stat.isFile()&&stat.size<=MAX,'Missing or oversized regular cold restore report');
  parseColdNativeReceipt(fs.readFileSync(file,'utf8'));
  console.log('PASS exact cold restore native log format and zero owned requests');
}
