'use strict';
const assert=require('node:assert/strict');
const {servePositive,checkExact,checkProfile}=require('./link-origin-uia-fixture.cjs');
const nonce='1'.repeat(32);
const fs=require('node:fs'),os=require('node:os'),path=require('node:path');
const {summarizeStages,fixtureStages}=require('./link-origin-menu-evidence.cjs');
function diagnosticChecks(){
  const parse=s=>summarizeStages(Buffer.from(s));
  assert.equal(parse('browser note: REDACTED\nl22.menu/armed\nl22.menu/installed\nl22.menu/not-link\n'),'armed,installed,not-link');
  const detail='frame-state/core=replacement/page=replacement/frame=replacement/link=a/editable=no';
  assert.equal(parse('l22.menu/'+detail+'\nl22.menu/not-main\n'),detail+',not-main');
  for(const invalid of [detail+'/extra',detail.replace('link=a','link=http://secret.invalid'),detail.replace('page=replacement','page=none'),detail.replace('core=', 'page=')])
    assert.equal(parse('l22.menu/'+invalid),'invalid-observation');
  assert.equal(parse('l22.menu/'+detail.replace('link=a','link=none').replace('editable=no','editable=yes')),detail.replace('link=a','link=none').replace('editable=no','editable=yes'));
  assert.equal(parse('browser note only\n'),'no-observation');
  assert.equal(parse('l22.menu/untrusted-value\n'),'invalid-observation');
  assert.equal(parse('l22.menu/armed\n'.repeat(25)),'invalid-observation');
  assert.equal(parse('x'.repeat(65537)),'invalid-observation');
  const parent=fs.realpathSync.native(os.tmpdir()), root=fs.mkdtempSync(path.join(parent,'l22-observe-'));
  try{
    assert.equal(fixtureStages(root),'unavailable');
    const d=path.join(root,'LiteRustBrowser','diagnostics'),file=path.join(d,'startup.log');fs.mkdirSync(d,{recursive:true});
    fs.writeFileSync(file,'not for output\r\nl22.menu/armed\r\nl22.menu/appended\r\n');
    assert.equal(fixtureStages(root),'armed,appended');
    fs.writeFileSync(file,Buffer.alloc(65537));assert.equal(fixtureStages(root),'unavailable');
  }finally{fs.rmSync(root,{recursive:true});}
}
(async()=>{
  diagnosticChecks();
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
