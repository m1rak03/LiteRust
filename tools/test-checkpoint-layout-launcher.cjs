'use strict';
// Linux-compatible checks of the fixture transport and its load-count oracle only.
const assert = require('node:assert/strict');
const { phasesFor, fixtureServer } = require('./test-nav-workflows-windows.cjs');
async function checkLayoutTransport(){
  assert.deepEqual(phasesFor('checkpoint'), ['checkpoint','layout']);
  assert.deepEqual(phasesFor('layout'), ['layout']);
  assert.equal(phasesFor().filter(x=>x==='layout').length,1);
  const { verifyLayoutHits } = require('./checkpoint-layout-fixture.cjs');
  const nonce='ab'.repeat(16), h=await fixtureServer(nonce,'layout');
  try {
    const base='http://127.0.0.1:'+h.port+'/'+nonce+'/';
    for(const end of ['form','left?other','right/','unused']) assert.equal((await fetch(base+end)).status,404);
    assert.equal((await fetch(base+'right',{method:'POST'})).status,404);
    const r=await fetch(base+'left');
    assert.equal(r.status,200);assert.match(await r.text(),/id="layout-left"/);
    assert.match(r.headers.get('content-security-policy'),/default-src 'none'/);
    assert.match(await (await fetch(base+'right')).text(),/id="layout-right"/);
    assert.deepEqual(h.hits,['left','right']);
    for(const wrong of [[],h.hits,['left','left','right','right'],['left','right','left','right','left']])assert.throws(()=>verifyLayoutHits(wrong));
    for(const end of ['right','left'])assert.equal((await fetch(base+end)).status,200);
    verifyLayoutHits(h.hits);
  } finally { await h.close(); }
  console.log('PASS nonce-bound two-document fixture; omitted, repeated and cross-phase loads rejected');
}
module.exports={checkLayoutTransport};
if(require.main===module)checkLayoutTransport().catch(e=>{console.error(e);process.exitCode=1});
