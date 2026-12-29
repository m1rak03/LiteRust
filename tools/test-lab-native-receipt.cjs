'use strict';
// Portable independent validator for the bounded receipt in the existing
// native.log. No browser, Windows process, network, or product IPC here.
const assert=require('node:assert/strict'),fs=require('node:fs');
const STAGES=[
  'owned foreground and initial model',
  'open Settings in the owned toolbar',
  'select Performance category',
  'open the separate lab tab',
  'no unsolicited memory sampling',
  'explicitly measure real Win32 resource inventory',
  'render complete observed private commit, working set and CPU',
  'sample frame intervals of this toolbar only',
  'finish exactly 24 frame intervals',
  'no unsolicited timer measurement',
  'start timer lateness through the owned toolbar',
  'finish exactly 24 bounded timer callbacks',
  'record bounded observed Lab display values'
];
const fields=['schema','scope','build_version','runtime_version','platform','private_commit_mib','sum_working_set_mib','cpu_percent','process_count','memory_coverage','cpu_coverage','frame_intervals','timer_lateness'];
const exact=(v,keys)=>!!v&&typeof v==='object'&&!Array.isArray(v)&&Object.keys(v).length===keys.length&&keys.every(k=>Object.hasOwn(v,k));
const num=(v,max)=>typeof v==='number'&&Number.isFinite(v)&&v>=0&&v<=max&&!Object.is(v,-0)&&Math.round(v*10)/10===v;
const count=v=>Number.isInteger(v)&&v>=2&&v<=128;
const nullable=(v,test)=>v===null||test(v);
const version=v=>typeof v==='string'&&v.length<=64&&/^\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?(?:\+[A-Za-z0-9.-]+)?$/.test(v);
const runtime=v=>typeof v==='string'&&/^\d{1,10}(?:\.\d{1,10}){1,3}$/.test(v);
const coverage=v=>exact(v,['observed','expected'])&&count(v.observed)&&v.observed===v.expected;
const timing=v=>exact(v,['median_ms','p95_ms','n'])&&num(v.median_ms,5000)&&num(v.p95_ms,5000)&&v.median_ms<=v.p95_ms&&v.p95_ms<5000&&v.n===24;
function validReceipt(x){
  if(!exact(x,fields)||x.schema!==1||x.scope!=='owned-native-lab-display'||
     !nullable(x.build_version,version)||!nullable(x.runtime_version,runtime)||!(x.platform===null||x.platform==='windows')||
     !nullable(x.private_commit_mib,v=>num(v,8589934592))||!nullable(x.sum_working_set_mib,v=>num(v,8589934592))||
     !nullable(x.cpu_percent,v=>num(v,100))||!nullable(x.process_count,count)||
     !nullable(x.memory_coverage,coverage)||!nullable(x.cpu_coverage,coverage)||
     !nullable(x.frame_intervals,timing)||!nullable(x.timer_lateness,timing))return false;
  const known=[x.process_count,x.memory_coverage?.expected??null,x.cpu_coverage?.expected??null].filter(v=>v!==null);
  return known.every(v=>v===known[0]);
}
// JSON.parse discards duplicate object keys. Count the real JSON key tokens
// (skipping escaped string content), and compare with the parsed key count.
function keyTokens(s){
  let n=0,i=0;
  while(i<s.length){
    if(s[i++]!=='"')continue;
    while(i<s.length){
      const c=s[i++];
      if(c==='\\'){i++;continue;}
      if(c==='"')break;
    }
    while(i<s.length&&/\s/.test(s[i]))i++;
    if(s[i]===':')n++;
  }
  return n;
}
function objectKeys(v){
  return v!==null&&typeof v==='object'?Object.keys(v).length+Object.values(v).reduce((n,x)=>n+objectKeys(x),0):0;
}
function parseNativeLabReceipt(log){
  // Fixed error messages; never echo an unvalidated log or arbitrary value.
  if(typeof log!=='string'||Buffer.byteLength(log,'utf8')>32768)throw Error('Invalid bounded Lab log');
  const text=log.endsWith('\r\n')?log.slice(0,-2):log.endsWith('\n')?log.slice(0,-1):log;
  const lines=text.split(/\r?\n/);
  const stages=lines.filter(line=>line.startsWith('ok: '));
  if(lines.length!==STAGES.length+2||stages.length!==STAGES.length||stages.some((s,i)=>s!=='ok: '+STAGES[i])||
     lines.at(-1)!=='PASS performance-lab; owned HTTP documents: 0'||
     lines.filter(s=>s.startsWith('PASS')).length!==1)throw Error('Missing native Lab acceptance stages');
  const reports=lines.flatMap((s,i)=>s.startsWith('LAB_SAMPLE ')?[i]:[]);
  const before=lines.indexOf('ok: '+STAGES[11]),after=lines.indexOf('ok: '+STAGES[12]);
  if(reports.length!==1||reports[0]!==before+1||after!==before+2||after!==lines.length-2||
     lines.filter(s=>s.startsWith('LAB_')).length!==1)throw Error('Missing or ambiguous Lab sample receipt');
  const raw=lines[reports[0]].slice('LAB_SAMPLE '.length);
  if(Buffer.byteLength(raw,'utf8')>2048)throw Error('Oversized Lab sample');
  let value;
  try{value=JSON.parse(raw);}catch{throw Error('Invalid Lab sample JSON');}
  if(!validReceipt(value)||keyTokens(raw)!==objectKeys(value))throw Error('Invalid Lab sample schema');
  return value;
}
function selfTest(){
  const data={
    schema:1,scope:'owned-native-lab-display',build_version:'0.22.0',runtime_version:'131.0.2903.86',platform:'windows',
    private_commit_mib:1234.5,sum_working_set_mib:2345.6,cpu_percent:7.1,process_count:4,
    memory_coverage:{observed:4,expected:4},cpu_coverage:{observed:4,expected:4},
    frame_intervals:{median_ms:16.7,p95_ms:33.3,n:24},timer_lateness:{median_ms:0,p95_ms:40,n:24}
  };
  const before=STAGES.slice(0,12).map(s=>'ok: '+s).join('\n');
  const after='ok: '+STAGES[12]+'\nPASS performance-lab; owned HTTP documents: 0';
  const line='LAB_SAMPLE '+JSON.stringify(data);
  const build=l=>before+'\n'+l+'\n'+after+'\n';
  assert.deepEqual(parseNativeLabReceipt(build(line)),data);
  const unknown=Object.fromEntries(fields.map(k=>[k,k==='schema'?1:k==='scope'?data.scope:null]));
  assert.deepEqual(parseNativeLabReceipt(build('LAB_SAMPLE '+JSON.stringify(unknown))),unknown);
  const fail=l=>assert.throws(()=>parseNativeLabReceipt(l),/Lab/);
  fail(build(line+'\n'+line));fail(before+'\n'+after);fail(build(line).replace('owned HTTP documents: 0','owned HTTP documents: 1'));
  fail(build(line).replace('ok: '+STAGES[4]+'\n',''));fail(build(line)+'trailing');
  fail('FAIL previous phase\n'+build(line));
  fail('arbitrary extra line\n'+build(line));
  fail(build(line).replace('ok: '+STAGES[5], 'unexpected line\nok: '+STAGES[5]));
  fail(build('LAB_SAMPLE '+JSON.stringify({...data,private_commit_mib:20.1234567})));
  fail(build('LAB_SAMPLE '+JSON.stringify({...data,timer_lateness:{median_ms:0.12,p95_ms:1,n:24}})));
  fail(build(line.replace('"cpu_percent":7.1','"cpu_percent":-0')));

  fail(build(line.replace('"cpu_percent":7.1','"cpu_percent":99,"cpu_percent":7.1')));
  fail(build(line.replace('"observed":4','"observed":4,"observed":4')));
  fail(build(line.replace('"cpu_percent":7.1','"cpu_percent":1e400')));
  for(const [k,v] of [
    ['profile_path','private'],['url','https://private.example'],['scope','other'],
    ['cpu_percent',101],['cpu_percent','0%'],['private_commit_mib',8589934593],['process_count',129],
    ['memory_coverage',{observed:3,expected:4}],['cpu_coverage',{observed:5,expected:5}],
    ['frame_intervals',{median_ms:20,p95_ms:10,n:24}],['timer_lateness',{median_ms:0,p95_ms:5000,n:24}],
    ['timer_lateness',{median_ms:0,p95_ms:1,n:23}],['runtime_version','131.0...2'],['build_version','C:\\private'],
    ['platform','linux']
  ])fail(build('LAB_SAMPLE '+JSON.stringify({...data,[k]:v})));
  const missing={...data};delete missing.process_count;fail(build('LAB_SAMPLE '+JSON.stringify(missing)));
  fail(build('LAB_SAMPLE '+JSON.stringify({...data,runtime_version:'1'.repeat(2048)})));
  console.log('PASS: typed owned Lab values, explicit null, strict 13 receipts and terminal HTTP0; invalid order/count/units/range/keys/duplicates rejected (synthetic logs only)');
}
if(require.main===module){
  if(process.argv.length===2)selfTest();
  else if(process.argv.length===3){
    const file=process.argv[2];assert(fs.statSync(file).size<=32768,'Oversized Lab log');
    parseNativeLabReceipt(fs.readFileSync(file,'utf8'));
    console.log('PASS: verified bounded structured Lab display receipt');
  }else throw Error('Usage: test-lab-native-receipt.cjs [native.log]');
}
module.exports={parseNativeLabReceipt};
