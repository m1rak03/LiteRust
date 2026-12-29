'use strict';
// Independent transport checks, not a WebView2 result. Every rejected attempt
// is counted so accidental background requests cannot masquerade as no traffic.
const assert=require('node:assert/strict');
const {queueServer,localEpoch}=require('./test-queues-windows.cjs');
(async()=>{
 const n='0a'.repeat(16);assert.throws(()=>queueServer('bad',()=>true));
 assert.equal(localEpoch(),new Date(2002,0,1,1,1,1).valueOf()/1000);
 let receipt=false;const h=await queueServer(n,()=>receipt);
 try{
  const root='http://127.0.0.1:'+h.port,path='/'+n+'/reading-twelve',get=(p,opt)=>fetch(root+p,opt);
  assert.equal((await get(path)).status,409);
  for(const route of ['deferred','reading-five','reading-nine','annotation']){
   assert.equal((await get('/'+n+'/'+route)).status,404);
  }
  assert.equal((await get(path+'?wrong')).status,404);
  assert.equal((await get(path,{method:'POST'})).status,404);
  assert.equal((await get('/wrong/reading-twelve')).status,404);
  const badHost=await new Promise((resolve,reject)=>require('node:http').get(root+path,{headers:{Host:'not-fixture.invalid'}},r=>{r.resume();resolve(r.statusCode)}).on('error',reject));
  assert.equal(badHost,404);
  receipt=true;
  const r=await get(path);assert.equal(r.status,200);
  assert.match(r.headers.get('content-security-policy'),/default-src 'none'/);
  assert.match(await r.text(),/id="queue-fixture">Only explicit reading open</);
  assert.equal((await get(path)).status,409);
  assert.deepEqual(h.hits,['reading-twelve']);assert.deepEqual(h.rejected,['early-or-repeat',...Array(8).fill('foreign'),'early-or-repeat']);
 }finally{await h.close();}
 console.log('PASS strict route, owner, method, query, nonce, early/replay and exact local date');
})().catch(e=>{console.error(e);process.exitCode=1});
