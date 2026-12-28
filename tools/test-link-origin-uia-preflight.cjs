'use strict';
const assert=require('node:assert/strict');
const {servePositive,checkExact,checkProfile}=require('./link-origin-uia-fixture.cjs');
const nonce='1'.repeat(32);
(async()=>{
  const f=await servePositive(nonce);
  try{
    const r=await fetch(f.base+'replacement'),html=await r.text();
    assert.equal(r.status,200); assert.ok(!html.includes('<script'));
    assert.ok(html.includes('href="popup" target="_blank"'));
    for(const route of ['popup','a','b'])assert.equal((await fetch(f.base+route)).status,200);
    checkExact(f); assert.equal((await fetch(f.base+'b')).status,200);
    assert.throws(()=>checkExact(f));
    assert.equal((await fetch(f.base+'other')).status,404);
    assert.equal((await fetch(f.base+'a',{method:'POST'})).status,404); assert.equal(f.rejected,2);
    for(const invalid of [['replacement','a','popup','b'],['replacement','popup','b'],['replacement','popup','a','b','unknown']])
      assert.throws(()=>checkExact({hits:invalid,rejected:0}));
    assert.throws(()=>checkExact({hits:['replacement','popup','a','b'],rejected:1}));
    const urls=['literust://newtab',...['replacement','popup','a','b'].map(r=>f.base+r)];
    const clean={tabs:urls.map(url=>({url,group:null})),groups:[]};
    checkProfile(clean,f.base,null);
    const mixed={tabs:clean.tabs.map((t,i)=>({...t,group:i>=2?1:null})),groups:[{id:1,title:'L22-x',color:'blue'}]};
    assert.throws(()=>checkProfile(mixed,f.base,'L22-x'));
    console.log('PASS: owned script-free source, exact positives and negative request/profile oracles; not a Windows UIA run.');
  }finally{await f.close();}
})().catch(e=>{console.error(e.message);process.exitCode=1;});
