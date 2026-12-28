'use strict';
// Standalone transport assertions: not a native WebView2 test.
const assert=require('node:assert/strict');
const { fixtureServer, phasesFor }=require('./test-nav-workflows-windows.cjs');
(async()=>{
  assert.deepEqual(phasesFor('work'),['work','reopen']);
  assert.throws(()=>phasesFor('reopen')); assert.throws(()=>phasesFor('other'));
  const h=await fixtureServer('ef'.repeat(16),'smart');
  try {
    const base='http://127.0.0.1:'+h.port+'/';
    assert.equal((await fetch(base+'ef'.repeat(16)+'/evidence')).status,404);
    assert.equal((await fetch(base+'foreign/form')).status,404);
    assert.equal((await fetch(base+'ef'.repeat(16)+'/form',{method:'POST'})).status,404);
    const r=await fetch(base+'ef'.repeat(16)+'/form');
    assert.equal(r.status,200); assert.match(await r.text(),/<textarea id="draft"/);
    assert.match(r.headers.get('content-security-policy'),/default-src 'none'/);
    assert.deepEqual(h.hits,['form']);
  } finally { await h.close(); }
  console.log('PASS phase isolation, route ownership, request method and local document');
})().catch(e=>{console.error(e);process.exitCode=1});
