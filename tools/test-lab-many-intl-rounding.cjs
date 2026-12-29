'use strict';
// Independently compare the Rust fixture oracle with actual ECMA Intl.
const assert=require('node:assert/strict'),fs=require('node:fs');
const path=process.argv[2];
assert(path && process.argv.length===3,'Expected synthetic Rust vector log');
assert(fs.statSync(path).size<=2*1024*1024,'Oversized synthetic vectors');
const text=fs.readFileSync(path,'utf8'),lines=text.split(/\r?\n/);
const rows=lines.flatMap(s=>{const m=/^ROUND_MANY (cpu|memory) ([0-9a-f]{16}) (0|[1-9]\d{0,11})$/.exec(s);return m?[[m[1],m[2],Number(m[3])]]:[];});
assert.equal(rows.length,27569);
assert.equal(lines.filter(s=>s==='ROUND_MANY_END 27569').length,1);
assert.equal(lines.filter(s=>s.startsWith('ROUND_MANY ')).length,rows.length);
assert.equal(rows.filter(r=>r[0]==='cpu').length,17005);
assert.equal(rows.filter(r=>r[0]==='memory').length,10564);
assert.match(text,/test result: ok\. 1 passed; 0 failed/);
function compare(values){
  const view=new DataView(new ArrayBuffer(8)),formats=[
    ['en',new Intl.NumberFormat('en',{maximumFractionDigits:1})],
    ['ru',new Intl.NumberFormat('ru',{maximumFractionDigits:1})]
  ];
  let mismatches=0,first=null;
  for(const [domain,bits,wanted] of values){
    view.setBigUint64(0,BigInt('0x'+bits));
    const x=view.getFloat64(0);
    if(!Number.isFinite(x)||x<0||Object.is(x,-0)||(domain==='cpu'&&x>100)||(domain==='memory'&&x>8589934592))throw Error('Invalid synthetic value');
    for(const [locale,fmt] of formats){
      const rendered=fmt.format(x);
      const normalized=locale==='en'?rendered.replace(/,/g,''):rendered.replace(/[\u00a0\u202f\s]/g,'').replace(',','.');
      const m=/^(\d+)(?:\.(\d))?$/.exec(normalized);
      const actual=m?Number(BigInt(m[1])*10n+BigInt(m[2]||'0')):-1;
      if(actual!==wanted){mismatches++;if(!first)first={domain,bits,x,locale,rendered,wanted};}
    }
  }
  return {values:values.length,comparisons:values.length*formats.length,mismatches,first};
}
(async()=>{
  const node=compare(rows);
  assert.equal(node.mismatches,0,JSON.stringify(node.first));
  console.log('Node '+process.version+' ICU '+process.versions.icu+': '+node.comparisons+' actual Intl display comparisons, 0 mismatches');
  if(process.env.LITERUST_CHROMIUM){
    const {chromium}=require('playwright');
    const browser=await chromium.launch({headless:true,executablePath:process.env.LITERUST_CHROMIUM,args:['--disable-background-networking','--disable-component-update','--disable-sync']});
    try {
      const context=await browser.newContext();await context.route('**/*',r=>r.abort());
      const page=await context.newPage(),requests=[];page.on('request',r=>requests.push(r.url()));
      const actual=await page.evaluate(compare,rows);
      assert.equal(actual.mismatches,0,JSON.stringify(actual.first));assert.deepEqual(requests,[]);
      console.log('Chromium '+browser.version()+': '+actual.comparisons+' actual Intl display comparisons, 0 mismatches; no requests');
      await context.close();
    }finally{await browser.close();}
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
