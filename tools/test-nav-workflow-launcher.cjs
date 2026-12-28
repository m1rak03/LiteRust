'use strict';
// Standalone transport assertions: not a native WebView2 test.
const assert=require('node:assert/strict');
const { fixtureServer, phasesFor }=require('./test-nav-workflows-windows.cjs');
(async()=>{
  assert.deepEqual(phasesFor('work'),['work','reopen']);
  assert.deepEqual(phasesFor('checkpoint-copy'),['context-copy']);
  assert.equal(phasesFor('all').filter(p=>p==='context-copy').length,1,'verified release phase must run once on packaged executable');
  assert.throws(()=>phasesFor('reopen')); assert.throws(()=>phasesFor('other'));
  assert.deepEqual(phasesFor('decision'),['decision','decision-reopen']);
  assert.throws(()=>phasesFor('decision-reopen'));
  const n='de'.repeat(16); let consent=false;
  const d=await fixtureServer(n,'decision',()=>consent);
  try {
    const at=(route,init)=>fetch('http://127.0.0.1:'+d.port+'/'+n+'/'+route,init);
    assert.equal((await at('form')).status,404);
    assert.equal((await at('decision-b',{method:'POST'})).status,404);
    assert.equal((await at('decision-a')).status,409);
    assert.equal((await at('decision-b')).status,409);
    consent=true;
    assert.equal((await at('decision-a')).status,409);
    const r=await at('decision-b');
    assert.equal(r.status,200);assert.match(await r.text(),/id="decision-document">Fixture second source/);
    assert.deepEqual(d.hits,['blocked:decision-a','blocked:decision-b','blocked:decision-a','decision-b']);
  } finally { await d.close(); }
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
  await require('./test-checkpoint-layout-launcher.cjs').checkLayoutTransport();
  await require('./test-goal-native-launcher.cjs').testGoalTransport();
  console.log('PASS phase isolation, route ownership, request method and local document');
})().catch(e=>{console.error(e);process.exitCode=1});
