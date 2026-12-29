'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs');
const {phasesFor,fixtureServer}=require('./test-nav-workflows-windows.cjs');
// Portable contract. This script never launches the native executable.
assert.deepEqual(phasesFor('performance-lab-many'),['performance-lab-many']);
assert(!phasesFor().includes('performance-lab-many'));
for(const bad of ['performance-lab-many ','Lab-many','performance-lab-many,all'])assert.throws(()=>phasesFor(bad));
const STAGES=[
  'owned hosted named Home ready',
  'ordinary workspace selected through owner queue',
  '23 distinct ordinary Home controllers ready',
  '24 global live page controllers and shared COM representatives',
  'existing Lab service selected through owner queue',
  'exact Lab owner and no unsolicited sample',
  'one manual hit-tested toolbar measurement',
  'one matching real sample and exact current workspace counts',
  'bounded display receipt and unchanged cohort with no additional requests'
];
const PASS='PASS performance-lab-many; owned HTTP documents: 0';
const data={
  schema:1,scope:'owned-native-lab-many-display',global_live:24,current_live:23,parked_live:1,current_total:24,current_service:1,current_unloaded:0,manual_requests:1,matched_results:1,
  display:{schema:1,scope:'owned-native-lab-display',build_version:'0.22.0',runtime_version:'131.0.2903.86',platform:'windows',
    private_commit_mib:1234.5,sum_working_set_mib:2345.6,cpu_percent:7.1,process_count:4,memory_coverage:{observed:4,expected:4},cpu_coverage:{observed:4,expected:4},frame_intervals:null,timer_lateness:null}
};
const line='LAB_MANY_SAMPLE '+JSON.stringify(data);
const before=STAGES.slice(0,-1).map(s=>'ok: '+s).join('\n'),after='ok: '+STAGES.at(-1)+'\n'+PASS;
const log=l=>before+'\n'+l+'\n'+after+'\n';
const {parseMany}=require('./lab-many-native-receipt.cjs');
async function selfTest(){
  assert.deepEqual(parseMany(log(line)),data);
  const fail=raw=>assert.throws(()=>parseMany(raw),/many-Lab/);
  fail('FAIL surprise\n'+log(line));fail(log(line)+'trailing');fail(log(line).replace('owned HTTP documents: 0','owned HTTP documents: 1'));fail(log(line+'\n'+line));fail(before+'\n'+after);
  fail(log(line).replace('ok: '+STAGES[3],'ok: 23 live'));fail(log(line).replace('ok: '+STAGES[2]+'\n',''));
  fail(log(line.replace('"global_live":24','"global_live":23,"global_live":24')));
  for(const [k,v] of [['global_live',23],['current_live',24],['parked_live',0],['current_total',25],['current_unloaded',1],['current_service',2],['manual_requests',2],['matched_results',0],['url','private']])fail(log('LAB_MANY_SAMPLE '+JSON.stringify({...data,[k]:v})));
  for(const [k,v] of [['private_commit_mib',20.12345],['private_commit_mib',null],['cpu_percent',101],['cpu_percent',null],['process_count',1],['process_count',129],['memory_coverage',{observed:3,expected:4}],['cpu_coverage',{observed:5,expected:5}],['runtime_version',null],['frame_intervals',{n:24}],['timer_lateness',{n:24}],['profile_path','private']])fail(log('LAB_MANY_SAMPLE '+JSON.stringify({...data,display:{...data.display,[k]:v}})));
  fail(log(line.replace('"cpu_percent":7.1','"cpu_percent":-0')));
  fail(log(line.replace('"observed":4','"observed":3,"observed":4')));
  const host=await fixtureServer('a'.repeat(32),'performance-lab-many');
  try {
    assert.deepEqual(host.hits,[]);
    const response=await fetch('http://127.0.0.1:'+host.port+'/unwanted');
    assert.equal(response.status,404);assert.equal(await response.text(),'');
    assert.deepEqual(host.hits,['unexpected']);
  }finally{await host.close();}
  console.log('PASS: exact isolated many-Lab phase and strict 24-global/23-current+1-parked terminal receipt; invalid counts, coverage, extra requests and malformed logs rejected (synthetic only)');
}
if(process.argv.length===2)selfTest().catch(error=>{console.error(error);process.exitCode=1;});
else if(process.argv.length===3){const f=process.argv[2];assert(fs.statSync(f).size<=32768,'Oversized many-Lab log');parseMany(fs.readFileSync(f,'utf8'));console.log('PASS: verified exact many-Lab native receipt');}
else throw Error('Expected optional many-Lab evidence log');
