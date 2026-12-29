'use strict';
const assert=require('node:assert/strict');
const {fixtureServer,phasesFor}=require('./test-nav-workflows-windows.cjs');
async function testGoalTransport(){
  assert.deepEqual(phasesFor('goal'),['goal','goal-reopen']);
  assert.throws(()=>phasesFor('goal-reopen'));
  assert.ok(phasesFor('all').includes('goal-reopen'));
  const nonce='a9'.repeat(16), server=await fixtureServer(nonce,'goal');
  try {
    const base='http://127.0.0.1:'+server.port;
    const at=(route,init)=>fetch(base+route,init);
    assert.equal((await at('/bad/goal')).status,404);
    assert.equal((await at('/'+nonce+'/evidence')).status,404);
    assert.equal((await at('/'+nonce+'/goal',{method:'POST'})).status,404);
    for(let i=0;i<3;i++){
      const r=await at('/'+nonce+'/goal');assert.equal(r.status,200);
      assert.match(await r.text(),/<title>Fixture goal<\/title>/);
      assert.match(r.headers.get('content-security-policy'),/default-src 'none'/);
    }
    assert.deepEqual(server.hits,['goal','goal','goal']);
  }finally{await server.close();}
}
module.exports={testGoalTransport};
if(require.main===module)testGoalTransport().then(()=>console.log('PASS exact local goal phase pairing and owned route')).catch(e=>{console.error(e);process.exitCode=1});
