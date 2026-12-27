// JS and Rust Office table renderers, real offline Chromium PDFs and Poppler.
// No Windows system print dialog or physical printer involved.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const {execFileSync} = require('node:child_process');
const {chromium} = require('playwright');

const root=path.resolve(__dirname,'..');
const text=(text,bold=false)=>({text,...(bold?{bold:true}:{})});
const cell=(...runs)=>({runs});
const block=(kind,value)=>({kind,runs:[text(value)]});
const source={documentId:'021d0c5a1732441eb420e45f37243407',revision:11};

const document={
  title:'Заявление',
  blocks:[
    block('paragraph','Проверка печати № 71'),
    {kind:'bullet',runs:[text('Начало списка')]},
    {kind:'table',rows:Array.from({length:40},(_,r)=>
      Array.from({length:3},(_,c)=>cell(text('ROW'+String(r+1).padStart(2,'0')+'C'+(c+1),true),
        text('\nПечать № 71\nСтрока таблицы'),...(r===0&&c===0?[text('\n<figure>текст & образец</figure>')]:[]))))},
    {kind:'number',runs:[text('Конец списка')]}
  ]
};
const tall={title:'Высокая строка',blocks:[{kind:'table',rows:[[
  cell(text(Array.from({length:170},(_,i)=>'HIGH'+String(i+1).padStart(3,'0')+' Строка').join('\n')))
]]}]};
const narrow={title:'Восемь столбцов',blocks:[{kind:'table',rows:[
  Array.from({length:8},(_,c)=>cell(text('Длинноесловобезпробелов'+c))),
  Array.from({length:8},()=>cell(text('字🙂字🙂字🙂')))
]}]};
const formats=[
  {paper:'A4',orientation:'portrait',margins:40,width:595.276,height:841.89},
  {paper:'Letter',orientation:'landscape',margins:15,width:792,height:612}
];

function nativeHTML(doc,{paper,orientation,margins}){
  return execFileSync(process.env.CARGO||'cargo',['run','--quiet','--locked','--no-default-features',
    '--example','office_print_table_fixture','--',JSON.stringify({paper,orientation,margins})],
    {cwd:root,input:JSON.stringify(doc),encoding:'utf8'});
}

function pdfInfo(file){
  const info=execFileSync('pdfinfo',[file],{encoding:'utf8'});
  const m=/^Pages:\s+(\d+)/m.exec(info),dims=/^Page size:\s*([\d.]+) x ([\d.]+) pts/m.exec(info);
  assert(m&&dims,info);
  return {pages:Number(m[1]),width:Number(dims[1]),height:Number(dims[2])};
}
function pdfText(file){
  return execFileSync('pdftotext',['-enc','UTF-8','-layout',file,'-'],{encoding:'utf8'});
}
function textBounds(file,layout){
  const bbox=execFileSync('pdftotext',['-bbox',file,'-'],{encoding:'utf8'});
  const words=[...bbox.matchAll(/<word xMin="([\d.]+)" yMin="[\d.]+" xMax="([\d.]+)"/g)];
  assert(words.length>0);
  const margin=layout.margins*72/25.4;
  assert(words.every(w=>+w[1]>=margin-2&&+w[2]<=layout.width-margin+2), 'PDF text escaped printable width');
}
function exactRows(pdf){
  const markers=[...pdf.matchAll(/ROW\d{2}C[123]/g)].map(m=>m[0]);
  const expected=Array.from({length:40},(_,r)=>[1,2,3].map(c=>'ROW'+String(r+1).padStart(2,'0')+'C'+c)).flat();
  assert.deepEqual(markers,expected,'all 120 cells must survive page breaks once and in row order');
  assert(pdf.includes('Заявление'));
  assert(pdf.includes('Проверка печати № 71'));
  assert.equal((pdf.match(/Печать № 71/g)||[]).length,120,'every cell keeps its Cyrillic text');
  assert(pdf.includes('Начало списка'));
  assert(pdf.includes('Конец списка'));
  assert(!pdf.includes('ДРУГАЯ СТРАНИЦА'));
}
(async()=>{
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),'literust-office-tables-'));
  const browser=await chromium.launch({headless:true});
  try{
    const ctx=await browser.newContext({offline:true});
    const network=[],errors=[];
    ctx.on('request',r=>{if(/^(?:https?|file):/i.test(r.url()))network.push(r.url())});
    ctx.on('page',p=>p.on('pageerror',e=>errors.push(e.message)));
    const editor=await ctx.newPage(), preview=await ctx.newPage(), ordinary=await ctx.newPage();
    await ordinary.setContent('<main>ДРУГАЯ СТРАНИЦА</main>');
    await editor.setContent('<main>Editor fixture</main>');
    await editor.addScriptTag({content:fs.readFileSync(path.join(root,'ui/office-print.js'),'utf8')});
    const renderers={
      js:async(doc,{paper,orientation,margins})=>editor.evaluate(({doc,opts})=>LiteRustOfficePrint.prepare(doc,opts).html,
        {doc,opts:{...source,paper,orientation,margins}}),
      ...(!process.argv.includes('--js-only')?{rust:async(doc,layout)=>nativeHTML(doc,layout)}:{})
    };
    for(const [name,render] of Object.entries(renderers)){
      for(const layout of formats){
        await preview.setContent(await render(document,layout));
        assert.equal(await preview.locator('main > ul').count(),1);
        assert.equal(await preview.locator('main > ol').count(),1);
        assert.equal(await preview.locator('main > table > tbody > tr').count(),40);
        assert.equal(await preview.locator('main > table td').count(),120);
        assert.equal(await preview.locator('td strong').count(),120);
        assert.equal(await preview.locator('td figure,script,iframe,img,a,embed,object').count(),0);
        assert.match(await preview.locator('td').first().innerText(),/<figure>текст & образец<\/figure>/);
        assert.equal(await preview.locator('td').first().evaluate(e=>getComputedStyle(e).borderTopStyle),'solid');
        await ordinary.bringToFront();
        await preview.bringToFront();
        const filename=name+'-'+layout.paper.toLowerCase()+'-table.pdf',file=path.join(dir,filename),m=layout.margins+'mm';
        await preview.pdf({path:file,format:layout.paper,landscape:layout.orientation==='landscape',
          preferCSSPageSize:true,margin:{top:m,bottom:m,left:m,right:m},displayHeaderFooter:false});
        const props=pdfInfo(file);
        assert(props.pages>1,'fixture must actually span multiple pages');
        assert(Math.abs(props.width-layout.width)<1&&Math.abs(props.height-layout.height)<1,JSON.stringify(props));
        exactRows(pdfText(file));
        textBounds(file,layout);
        console.log('PASS',name,layout.paper,layout.orientation,props.pages+' pages', '120 cell markers once, in order and within margins');
        if(process.env.LITERUST_OFFICE_PRINT_QA_DIR)fs.copyFileSync(file,path.join(process.env.LITERUST_OFFICE_PRINT_QA_DIR,filename));
      }
      // A single row taller than an entire page must still print all of its text.
      const layout=formats[0];
      await preview.setContent(await render(tall,layout));
      const file=path.join(dir,name+'-tall-row.pdf');
      await preview.pdf({path:file,preferCSSPageSize:true,displayHeaderFooter:false});
      const props=pdfInfo(file), contents=pdfText(file);
      assert(props.pages>1);
      const markers=[...contents.matchAll(/HIGH\d{3}/g)].map(m=>m[0]);
      assert.deepEqual(markers,Array.from({length:170},(_,i)=>'HIGH'+String(i+1).padStart(3,'0')),
        'over-page row must not be clipped, omitted, duplicated or reordered');
      textBounds(file,layout);
      console.log('PASS',name,'single over-page row',props.pages+' pages','170 lines once, in order');
      if(process.env.LITERUST_OFFICE_PRINT_QA_DIR)fs.copyFileSync(file,path.join(process.env.LITERUST_OFFICE_PRINT_QA_DIR,name+'-tall-row.pdf'));

      await preview.setViewportSize({width:280,height:500});
      await preview.setContent(await render(narrow,layout));
      const geo=await preview.evaluate(()=>{
        const table=document.querySelector('table'),t=table.getBoundingClientRect();
        return {width:innerWidth,total:document.documentElement.scrollWidth,
          table:t.width,cellWidths:[...table.querySelectorAll('td')].map(td=>[td.scrollWidth,td.clientWidth])};
      });
      assert(geo.total<=geo.width&&geo.table>150&&geo.table<=geo.width,JSON.stringify(geo));
      assert(geo.cellWidths.every(([scroll,client])=>scroll<=client+1),JSON.stringify(geo));
      console.log('PASS',name,'eight-column narrow preview',Math.round(geo.table)+'px','no clipped cell or horizontal overflow');
    }

    await editor.evaluate(({source})=>{
      const make=(rows)=>({title:'Tables',blocks:[{kind:'table',rows}]});
      const blank={runs:[]};
      const grid=(r,c)=>Array.from({length:r},()=>Array.from({length:c},()=>blank));
      const table=(rows)=>({kind:'table',rows});
      const rejected=doc=>{try{LiteRustOfficePrint.prepare(doc,source)}catch{return}throw Error('Invalid table accepted')};
      for(const rows of [[],[[]],[[blank],[blank,blank]],grid(41,1),grid(1,9),[[{runs:[],html:'<x>'}]],
        [[{runs:[{text:9}]}]],[[{runs:[{text:'a',italic:'true'}]}]],[[{runs:[{text:'a',href:'https://example.invalid'}]}]]])rejected(make(rows));
      rejected({title:'x',blocks:[{kind:'table',rows:[[blank]],runs:[]}]});
      rejected({title:'x',blocks:[table(grid(40,8)),table(grid(40,8)),table(grid(40,8)),table(grid(9,8))]});
      rejected({title:'x',blocks:[table([[{runs:Array(4096).fill({text:''})}]]),{kind:'paragraph',runs:[{text:'x'}]}]});
      LiteRustOfficePrint.prepare({title:'x',blocks:[table(grid(40,8)),table(grid(40,8)),table(grid(40,8)),table(grid(8,8))]},source);
      LiteRustOfficePrint.prepare(make([[{runs:Array(4096).fill({text:''})}]]),source);
    },{source});
    assert.deepEqual(network,[]);
    assert.deepEqual(errors,[]);
    console.log('PASS typed table validation; no outside requests or page errors');
  }finally{await browser.close();fs.rmSync(dir,{recursive:true,force:true})}
})().catch(e=>{console.error(e);process.exitCode=1});
