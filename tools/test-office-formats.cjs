// Run from a clean checkout with Node and Python 3. --readers additionally
// opens emitted files with python-docx/openpyxl. --browser checks browser bytes.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const vm = require('node:vm');
const {spawnSync} = require('node:child_process');
const source = path.resolve(__dirname, '../ui/office-formats.js');
const title = 'Заявление';
const doc = {title, blocks: [
  {kind:'heading1',runs:[{text:'Проверка печати № 71'}]},
  {kind:'paragraph',runs:[{text:'  Кот & <овца> ',bold:true},{text:'\tвторая\nстрока 😸',italic:true,underline:true}]},
  {kind:'heading2',runs:[{text:'Далее'}]},
  {kind:'number',runs:[{text:'Раз'}]},{kind:'number',runs:[{text:'Два'}]},
  {kind:'bullet',runs:[{text:'•'}]},{kind:'number',runs:[{text:'Снова один'}]},
  {kind:'paragraph',runs:[]}
]};
const sheet = [
  [' Наименование ', '0012', '=1+2', '+07', '1e10', '', 'https://example.invalid/'],
  ['Медь & < > / 😸', 'первая\nвторая', 'A\tB', 'до\rпосле'],
  Array.from({length:26}, (_,i) => 'колонка '+(i+1))
].map(row=>row.concat(Array(26-row.length).fill('')));
const py = String.raw`
import sys, zipfile, posixpath, xml.etree.ElementTree as ET
from pathlib import Path
directory = Path(sys.argv[1]); readers = sys.argv[2] == "yes"
W="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
S="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
C="http://schemas.openxmlformats.org/package/2006/content-types"
R="http://schemas.openxmlformats.org/package/2006/relationships"
def parts(name, expected, main):
    with zipfile.ZipFile(directory/name) as z:
        assert z.testzip() is None and len(z.namelist()) == len(expected)
        assert set(z.namelist()) == expected
        d = {p:ET.fromstring(z.read(p)) for p in expected}
    ct = {x.get('PartName','').lstrip('/'): x.get('ContentType') for x in d['[Content_Types].xml']}
    assert ct.get(main,'').endswith('.main+xml')
    for part,xml in d.items():
        if not part.endswith('.rels'): continue
        ids = set()
        for rel in xml.findall('{%s}Relationship'%R):
            assert rel.get('TargetMode','Internal') == 'Internal'
            assert rel.attrib['Id'] not in ids
            ids.add(rel.attrib['Id'])
            start = posixpath.dirname(posixpath.dirname(part))
            target = posixpath.normpath(posixpath.join(start,rel.attrib['Target']))
            assert target in expected, (part,target)
    return d
a=parts('sample.docx',{'[Content_Types].xml','_rels/.rels','docProps/core.xml','word/document.xml','word/_rels/document.xml.rels','word/styles.xml','word/numbering.xml'},'word/document.xml')
b=parts('sample.xlsx',{'[Content_Types].xml','_rels/.rels','xl/workbook.xml','xl/_rels/workbook.xml.rels','xl/worksheets/sheet1.xml'},'xl/workbook.xml')
def w(t):return '{%s}%s'%(W,t)
paras=a['word/document.xml'].find(w('body')).findall(w('p'))
assert len(paras)==9
ids=[p.find('./'+w('pPr')+'/'+w('numPr')+'/'+w('numId')).attrib[w('val')] for p in paras[4:8]]
assert ids[0]==ids[1] and ids[0]!=ids[2] and ids[0]!=ids[3]
def cells(xml):return xml.findall('.//{%s}c'%S)
assert all(c.get('t')=='inlineStr' for c in cells(b['xl/worksheets/sheet1.xml']))
assert not b['xl/worksheets/sheet1.xml'].findall('.//{%s}f'%S)
assert 'Z3' in [c.get('r') for c in cells(b['xl/worksheets/sheet1.xml'])]
print('PASS ZIP CRC, all OPC parts/content types/internal relationships, Word lists and spreadsheet literal cell typing')
if readers:
    from docx import Document
    from openpyxl import load_workbook
    d=Document(directory/'sample.docx')
    assert d.core_properties.title=='Заявление'
    p=d.paragraphs
    assert p[0].text=='Заявление' and p[1].text=='Проверка печати № 71'
    assert p[1].style.style_id=='Heading1' and p[3].style.style_id=='Heading2'
    assert p[2].text=='  Кот & <овца> \tвторая\nстрока 😸'
    assert p[2].runs[0].bold and p[2].runs[1].italic and p[2].runs[1].underline
    assert p[8].text==''
    wb=load_workbook(directory/'sample.xlsx', data_only=False); ws=wb.active
    assert len(wb.sheetnames)==1 and ws.max_row==3 and ws.max_column==26
    assert [c.value for c in ws[1][:7]]==[' Наименование ','0012','=1+2','+07','1e10','','https://example.invalid/']
    assert [c.value for c in ws[2][:4]]==['Медь & < > / 😸','первая\nвторая','A\tB','до\rпосле']
    assert ws['Z3'].value=='колонка 26' and ws['C1'].data_type=='s'
    assert ws['G1'].hyperlink is None
    print('PASS python-docx reopens text/headings/emphasis/lists; openpyxl reopens 3 rows/26 columns, formulas and URLs inert')
`;
(async()=>{
  assert(fs.existsSync(source),'Missing offline Office export module');
  const script=fs.readFileSync(source,'utf8');
  const window={};
  vm.runInNewContext(script,{window,TextEncoder,Uint8Array,DataView});
  const api=window.LiteRustOfficeFormats;
  assert(api&&typeof api.exportDocx==='function'&&typeof api.exportXlsx==='function');
  const original=JSON.stringify([doc,sheet]);
  const d=Buffer.from(api.exportDocx(doc)), s=Buffer.from(api.exportXlsx(sheet));
  assert.deepEqual(d,Buffer.from(api.exportDocx(doc)));
  assert.deepEqual(s,Buffer.from(api.exportXlsx(sheet)));
  assert.equal(JSON.stringify([doc,sheet]),original);
  assert.equal(d.readUInt32LE(0),0x04034b50);assert.equal(s.readUInt32LE(0),0x04034b50);
  const invalidDoc=(value)=>assert.throws(()=>api.exportDocx(value));
  for(const data of [null,{}, {title,blocks:[{kind:'foreign',runs:[]}]},
    {title,blocks:[{kind:'paragraph',runs:[{text:'ok',href:'external'}]}]},
    {title,blocks:[{kind:'paragraph',runs:[{text:'a',bold:'yes'}]}]},
    {title:'\u0000',blocks:[]}, {title:'\ud800',blocks:[]},
    {title:'X'.repeat(65537),blocks:[]}, {title,blocks:Array(100000).fill(doc.blocks[0])}])invalidDoc(data);
  for(const grid of [{},[42],[[123]],[['\udc00']],[['a\u0000']],[['x'.repeat(32768)]],
    [Array(17000).fill('x')],Array(100000).fill(['x'])])assert.throws(()=>api.exportXlsx(grid));
  // The reserved OOXML escapes must never be silently interpreted by Excel.
  assert.throws(()=>api.exportXlsx([['_x000A_']]));
  invalidDoc({title:'Я'.repeat(257),blocks:[doc.blocks[1]]});
  invalidDoc({title:'empty',blocks:[]});
  invalidDoc({title,blocks:Array(2049).fill({kind:'paragraph',runs:[]})});
  invalidDoc({title,blocks:[{kind:'paragraph',runs:Array(4097).fill({text:'A'})}]});
  invalidDoc({title,blocks:[{kind:'paragraph',runs:[{text:'x'.repeat(512*1024)}]}]});
  assert.doesNotThrow(()=>api.exportDocx({title:'Я'.repeat(256),blocks:[{kind:'paragraph',runs:[]}]}));
  for (const grid of [[],[[]],[['a'],['a','b']],[Array(27).fill('x')],Array(129).fill(['x']),
    [['x'.repeat(2049)]],Array.from({length:65},()=>['Я'.repeat(2048)])])assert.throws(()=>api.exportXlsx(grid));
  assert.doesNotThrow(()=>api.exportXlsx([['x'.repeat(2048)]]));
  console.log('PASS deterministic bytes, immutable inputs, invalid models, document and sheet budget boundaries');
  const dir=process.env.OFFICE_FIXTURES_DIR||fs.mkdtempSync(path.join(os.tmpdir(),'literust-office-formats-'));
  fs.mkdirSync(dir,{recursive:true});
  try{
    fs.writeFileSync(path.join(dir,'sample.docx'),d);
    fs.writeFileSync(path.join(dir,'sample.xlsx'),s);
    const result=spawnSync(process.env.PYTHON||(process.platform==='win32'?'python':'python3'), ['-c',py,dir,process.argv.includes('--readers')?'yes':'no'],{encoding:'utf8'});
    if(result.error)throw result.error;
    process.stdout.write(result.stdout);process.stderr.write(result.stderr);assert.equal(result.status,0);
    if(process.argv.includes('--browser')){
      const {chromium}=require('playwright');
      const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_PATH?{executablePath:process.env.CHROMIUM_PATH}:{})});
      try{
        const context=await browser.newContext({offline:true}); const page=await context.newPage();
        const requests=[];page.on('request',r=>requests.push(r.url()));
        await page.addScriptTag({content:script});
        const got=await page.evaluate(([doc,sheet])=>[
          window.LiteRustOfficeFormats.exportDocx(doc),window.LiteRustOfficeFormats.exportXlsx(sheet)
        ].map(a=>Array.from(a)),[doc,sheet]);
        assert.deepEqual(Buffer.from(got[0]),d);assert.deepEqual(Buffer.from(got[1]),s);assert.deepEqual(requests,[]);
        console.log('PASS offline Chromium and Node emit byte-identical DOCX/XLSX with no network requests');
      }finally{await browser.close();}
    }
  }finally{if(!process.env.OFFICE_FIXTURES_DIR)fs.rmSync(dir,{recursive:true,force:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
