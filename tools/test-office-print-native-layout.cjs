// Native-style Rust HTML → offline Chromium PDF. Requires Playwright and Poppler.
// Does not launch WebView2, choose/submit a physical print device, or make network requests.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');
const exact = require('./office-native-layout.fixture.json');
const base = path.resolve(__dirname, '..');

const cases = [
  { paper:'A4',orientation:'portrait',margins:0, width:595.276,height:841.89 },
  { paper:'A4',orientation:'landscape',margins:18, width:841.89,height:595.276 },
  { paper:'Letter',orientation:'portrait',margins:40, width:612,height:792 },
  { paper:'Letter',orientation:'landscape',margins:15, width:792,height:612 }
];

function render({paper,orientation,margins}) {
  return execFileSync(process.env.CARGO || 'cargo', ['run','--quiet','--locked',
    '--no-default-features','--example','office_print_fixture','--',
    JSON.stringify({paper,orientation,margins})],{cwd:base,encoding:'utf8'});
}

function pdfInfo(filename) {
  const info=execFileSync('pdfinfo',[filename],{encoding:'utf8'});
  assert.match(info,/^Pages:\s+1\s*$/m);
  const dims=/^Page size:\s*([\d.]+) x ([\d.]+) pts/m.exec(info);
  assert(dims,info);
  return {width:Number(dims[1]),height:Number(dims[2])};
}

(async()=>{
  const temp=fs.mkdtempSync(path.join(os.tmpdir(),'literust-native-layout-'));
  const browser=await chromium.launch({headless:true});
  try {
    const context=await browser.newContext({offline:true});
    const network=[],errors=[];
    context.on('request',r=>{ if (/^(?:https?|file):/i.test(r.url())) network.push(r.url()); });
    context.on('page',p=>p.on('pageerror',e=>errors.push(e.message)));
    const preview=await context.newPage(), ordinary=await context.newPage();
    await ordinary.setContent('<main>ДРУГАЯ СТРАНИЦА</main>');
    for (const layout of cases) {
      const html=render(layout);
      await preview.setContent(html);
      assert.equal(await preview.title(),exact.title);
      assert.equal(await preview.locator('ol > li').count(),2);
      assert.equal(await preview.locator('figure,script,iframe,img,object,embed,a,form,link').count(),0);
      assert.match(await preview.locator('main').innerText(),/<figure>образец<\/figure>/);
      // Explicitly switch to a different tab before printing the owned preview.
      await ordinary.bringToFront();
      await preview.bringToFront();
      const filename=layout.paper.toLowerCase()+'-'+layout.orientation+'.pdf';
      const file=path.join(temp,filename), m=layout.margins+'mm';
      // Match native WebView2's intent: portrait base size, independent landscape
      // flag, explicit print margins, no extra header/footer. CSS must agree.
      await preview.pdf({path:file,format:layout.paper,landscape:layout.orientation==='landscape',
        preferCSSPageSize:true,margin:{top:m,bottom:m,left:m,right:m},displayHeaderFooter:false});
      const dims=pdfInfo(file);
      assert(Math.abs(dims.width-layout.width)<1&&Math.abs(dims.height-layout.height)<1,
        filename+': unexpected dimensions '+JSON.stringify(dims));
      const text=execFileSync('pdftotext',['-enc','UTF-8','-layout',file,'-'],{encoding:'utf8'});
      for (const value of [exact.title,exact.blocks[0].runs[0].text,exact.blocks[1].runs[0].text,
        exact.blocks[2].runs[0].text]) assert(text.includes(value),text);
      assert(!text.includes('ДРУГАЯ СТРАНИЦА'),text);
      const bbox=execFileSync('pdftotext',['-bbox',file,'-'],{encoding:'utf8'});
      const x=/<word xMin="([\d.]+)"[^>]*>Заявление<\/word>/.exec(bbox);
      assert(x,bbox);
      assert(Math.abs(+x[1]-layout.margins*72/25.4)<2,
        filename+': margin missing or doubled '+x[1]);
      console.log('PASS',layout.paper,layout.orientation,layout.margins+'mm',
        dims.width+'×'+dims.height+'pt','title xMin='+x[1]+'pt, original text only');
      if(process.env.LITERUST_OFFICE_PRINT_QA_DIR)
        fs.copyFileSync(file,path.join(process.env.LITERUST_OFFICE_PRINT_QA_DIR,filename));
    }
    await preview.setViewportSize({width:280,height:500});
    await preview.setContent(render({paper:'A4',orientation:'portrait',margins:40}));
    const geometry=await preview.evaluate(()=>{
      const css=getComputedStyle(document.body);
      return {available:document.body.clientWidth-parseFloat(css.paddingLeft)-parseFloat(css.paddingRight),
        total:document.documentElement.scrollWidth,width:innerWidth};
    });
    assert(geometry.total<=geometry.width&&geometry.available>=165,JSON.stringify(geometry));
    assert.deepEqual(errors,[]);
    assert.deepEqual(network,[]);
    console.log('PASS narrow preview; all four PDF tests offline, no page errors or outside requests');
  } finally {
    await browser.close();
    fs.rmSync(temp,{recursive:true,force:true});
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
