'use strict';
// Independent strict parser for one explicit many-Lab log, not the old 13 receipts.
const stages=[
  'owned hosted named Home ready',
  'ordinary workspace selected through owner queue',
  '23 distinct ordinary Home controllers ready',
  '24 global live page controllers and shared COM representatives',
  'existing Lab service selected through owner queue',
  'exact Lab owner and no unsolicited sample',
  'one manual hit-tested toolbar measurement',
  'one matching real sample and exact current workspace counts',
  'bounded display receipt and unchanged cohort with no additional requests'
].map(s=>'ok: '+s);
const fields=['schema','scope','global_live','current_live','parked_live','current_total','current_service','current_unloaded','manual_requests','matched_results','display'];
const displayFields=['schema','scope','build_version','runtime_version','platform','private_commit_mib','sum_working_set_mib','cpu_percent','process_count','memory_coverage','cpu_coverage','frame_intervals','timer_lateness'];
const exact=(v,keys)=>v&&typeof v==='object'&&!Array.isArray(v)&&Object.keys(v).length===keys.length&&keys.every(k=>Object.hasOwn(v,k));
const num=(v,max)=>typeof v==='number'&&Number.isFinite(v)&&v>=0&&v<=max&&!Object.is(v,-0)&&Math.round(v*10)/10===v;
const count=v=>Number.isInteger(v)&&v>=2&&v<=128;
const version=v=>typeof v==='string'&&v.length<=64&&/^\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?(?:\+[A-Za-z0-9.-]+)?$/.test(v);
const runtime=v=>typeof v==='string'&&/^\d{1,10}(?:\.\d{1,10}){1,3}$/.test(v);
function duplicateFree(raw, value){
  let n=0,i=0;
  while(i<raw.length){
    if(raw[i++]!=='"')continue;
    while(i<raw.length){const c=raw[i++];if(c==='\\'){i++;continue;}if(c==='"')break;}
    while(i<raw.length&&/\s/.test(raw[i]))i++;
    if(raw[i]===':')n++;
  }
  const keys=v=>v!==null&&typeof v==='object'?Object.keys(v).length+Object.values(v).reduce((total,x)=>total+keys(x),0):0;
  return n===keys(value);
}
function valid(v){
  if(!exact(v,fields)||v.schema!==1||v.scope!=='owned-native-lab-many-display'||
     v.global_live!==24||v.current_live!==23||v.parked_live!==1||v.current_total!==24||v.current_service!==1||
     !Object.is(v.current_unloaded,0)||v.manual_requests!==1||v.matched_results!==1)return false;
  const d=v.display;
  const coverage=c=>exact(c,['observed','expected'])&&c.observed===d.process_count&&c.expected===d.process_count;
  return exact(d,displayFields)&&d.schema===1&&d.scope==='owned-native-lab-display'&&version(d.build_version)&&runtime(d.runtime_version)&&d.platform==='windows'&&
    num(d.private_commit_mib,8589934592)&&num(d.sum_working_set_mib,8589934592)&&num(d.cpu_percent,100)&&count(d.process_count)&&
    coverage(d.memory_coverage)&&coverage(d.cpu_coverage)&&d.frame_intervals===null&&d.timer_lateness===null;
}
function parseMany(log){
  if(typeof log!=='string'||Buffer.byteLength(log,'utf8')>32768)throw Error('Oversized many-Lab log');
  const text=log.endsWith('\r\n')?log.slice(0,-2):log.endsWith('\n')?log.slice(0,-1):log;
  const lines=text.split(/\r?\n/),pos=stages.length-1;
  if(lines.length!==stages.length+2||stages.slice(0,-1).some((s,i)=>lines[i]!==s)||lines[pos+1]!==stages.at(-1)||
    lines.at(-1)!=='PASS performance-lab-many; owned HTTP documents: 0'||!lines[pos].startsWith('LAB_MANY_SAMPLE '))throw Error('Missing exact many-Lab terminal receipts');
  const raw=lines[pos].slice('LAB_MANY_SAMPLE '.length);
  if(Buffer.byteLength(raw,'utf8')>2048)throw Error('Oversized many-Lab receipt');
  let value;try{value=JSON.parse(raw);}catch{throw Error('Invalid many-Lab JSON');}
  if(!valid(value)||!duplicateFree(raw,value))throw Error('Invalid many-Lab receipt schema');
  return value;
}
module.exports={parseMany};
