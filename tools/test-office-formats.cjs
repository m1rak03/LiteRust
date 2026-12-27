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
# Independent, compressed packages and local negative inputs for import tests.
def read_parts(name):
    with zipfile.ZipFile(directory/name) as z:return {k:z.read(k) for k in z.namelist()}
def make_zip(name,parts,method=zipfile.ZIP_DEFLATED):
    with zipfile.ZipFile(directory/name,'w',method) as z:
        for k,v in parts.items():z.writestr(k,v)
docparts=read_parts('sample.docx'); sheetparts=read_parts('sample.xlsx')
make_zip('compressed.docx', docparts);make_zip('compressed.xlsx',sheetparts)
# Construct a real minimal text-only WordprocessingML independently of JS output.
make_zip('independent.docx',{
    '[Content_Types].xml':f'<Types xmlns="{C}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
    '_rels/.rels':f'<Relationships xmlns="{R}"><Relationship Id="rId6" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
    'word/document.xml':f'<w:document xmlns:w="{W}"><w:body><w:p><w:r><w:rPr><w:i/></w:rPr><w:t>Независимый &amp; безопасный</w:t><w:tab/><w:br/><w:t>Абзац</w:t></w:r></w:p></w:body></w:document>'
})
ss=f'<sst xmlns="{S}" count="2" uniqueCount="2"><si><t>Независимые строки</t></si><si><t xml:space="preserve"> =5+5 </t></si></sst>'
minimal=dict(sheetparts)
minimal['[Content_Types].xml']=minimal['[Content_Types].xml'].replace(b'</Types>',b'<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>')
minimal['xl/_rels/workbook.xml.rels']=minimal['xl/_rels/workbook.xml.rels'].replace(b'</Relationships>',b'<Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/></Relationships>')
minimal['xl/sharedStrings.xml']=ss
minimal['xl/worksheets/sheet1.xml']=f'<worksheet xmlns="{S}"><dimension ref="A1:C3"/><sheetData><row r="2"><c r="A2" t="s"><v>0</v></c><c r="C2" t="s"><v>1</v></c></row><row r="3"><c r="B3" t="n"><v>42.5</v></c></row></sheetData></worksheet>'
make_zip('independent.xlsx', minimal)
def change(name,parts,part,old,new):
    copy=dict(parts);assert old in copy[part];copy[part]=copy[part].replace(old,new,1);make_zip(name,copy)
change('external.docx',docparts,'_rels/.rels',b'Target="word/document.xml"',b'TargetMode="External" Target="https://example.invalid/document.xml"')
change('table.docx',docparts,'word/document.xml',b'<w:body>',b'<w:body><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>')
change('xml-doctype.docx',docparts,'word/document.xml',b'<w:document',b'<!DOCTYPE w:document [<!ENTITY hidden "local">]><w:document')
change('formula.xlsx',sheetparts,'xl/worksheets/sheet1.xml',b'<c r="A1" t="inlineStr">',b'<c r="A1" t="inlineStr"><f>1+2</f>')
change('hidden.xlsx',sheetparts,'xl/workbook.xml',b'sheetId="1"',b'sheetId="1" state="hidden"')
change('sheet2.xlsx',sheetparts,'xl/workbook.xml',b'</sheets>',b'<sheet name="Sheet2" sheetId="2" r:id="rId1"/></sheets>')
change('duplicate-cell.xlsx',sheetparts,'xl/worksheets/sheet1.xml',b'<c r="B1"',b'<c r="A1"')
change('oversized-row.xlsx',sheetparts,'xl/worksheets/sheet1.xml',b'<row r="1">',b'<row r="129">')
change('reserved.xlsx',sheetparts,'xl/worksheets/sheet1.xml',b'0012',b'_x000A_')
change('unknown-format.xlsx',sheetparts,'xl/worksheets/sheet1.xml',b'<c r="A1"',b'<c s="1" r="A1"')
change('stray-word-text.docx',docparts,'word/document.xml',b'<w:body>',b'<w:body>\xc2\xa0')
change('hidden-row.xlsx',sheetparts,'xl/worksheets/sheet1.xml',b'<row r="1">',b'<row r="1" hidden="1">')
change('hyperlink.xlsx',sheetparts,'xl/worksheets/sheet1.xml',b'</worksheet>',b'<hyperlinks><hyperlink ref="A1" location="A2"/></hyperlinks></worksheet>')
change('macro.docx',docparts,'[Content_Types].xml',b'wordprocessingml.document.main+xml',b'wordprocessingml.document.macroEnabled.main+xml')
change('word-lists.docx',docparts,'word/numbering.xml',b'w:startOverride w:val="1"',b'w:startOverride w:val="4"')
change('word-format.docx',docparts,'word/document.xml',b'<w:b/>',b'<w:color w:val="ff0000"/>')
change('word-off-format.docx',docparts,'word/document.xml',b'<w:r><w:t xml:space="preserve">'+ 'Проверка'.encode(),b'<w:r><w:rPr><w:b w:val="0"/></w:rPr><w:t xml:space="preserve">'+ 'Проверка'.encode())
change('shared-oob.xlsx',{**minimal,'xl/worksheets/sheet1.xml':minimal['xl/worksheets/sheet1.xml'].encode()},'xl/worksheets/sheet1.xml',b'<v>0</v>',b'<v>3</v>')
# A standard compressed ZIP whose declared entry size no longer matches the
# actual local synthetic text. Both headers are changed, so streaming must abort.
import struct
altered=bytearray((directory/'compressed.docx').read_bytes())
end=len(altered)-22; cp=struct.unpack_from('<I',altered,end+16)[0]
while cp<end:
    name_len,extra,comment=struct.unpack_from('<HHH',altered,cp+28)
    if altered[cp+46:cp+46+name_len]==b'word/document.xml':
        local=struct.unpack_from('<I',altered,cp+42)[0]
        struct.pack_into('<I',altered,local+22,1)
        struct.pack_into('<I',altered,cp+24,1);break
    cp+=46+name_len+extra+comment
else:assert False
(directory/'size-mismatch.docx').write_bytes(altered)
make_zip('unlisted-path.xlsx',{**sheetparts,'../extra.xml':'<extra/>'})
make_zip('unknown-part.docx',{**docparts,'word/extra.xml':'<extra/>'})
# Stored ZIP: corruption without valid CRC adjustment, truncation/body conflict.
corrupt=bytearray((directory/'sample.docx').read_bytes());idx=corrupt.find(b'<w:document');assert idx!=-1
corrupt[idx+1]^=1;(directory/'corrupt.docx').write_bytes(corrupt)
(directory/'truncated.xlsx').write_bytes((directory/'sample.xlsx').read_bytes()[:-1])
# Valid CRC/ZIP with too-large XML entry; metadata alone must reject before inflate.
make_zip('too-large.docx',{**docparts,'word/document.xml':' '*(8*1024*1024+1)})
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
    d.add_paragraph('Независимый абзац')
    d.save(directory/'writer.docx')
    from openpyxl import Workbook
    independent=Workbook();cells=independent.active
    cells['A1']='Независимо';cells['B2']='0012';cells['C2']='=1+2';cells['C2'].data_type='s';cells['A3']=42
    independent.save(directory/'writer.xlsx')
`;
(async()=>{
  assert(fs.existsSync(source),'Missing offline Office export module');
  const script=fs.readFileSync(source,'utf8');
  const window={};
  vm.runInNewContext(script,{window,TextEncoder,Uint8Array,DataView});
  const api=window.LiteRustOfficeFormats;
  assert(api&&typeof api.exportDocx==='function'&&typeof api.exportXlsx==='function');
  assert(typeof api.importDocx==='function'&&typeof api.importXlsx==='function','Missing Office import entry points');
  await assert.rejects(api.importDocx(new Uint8Array(0)),err=>typeof err.code==='string');
  await assert.rejects(api.importXlsx(new Uint8Array(8*1024*1024+1)),err=>typeof err.code==='string');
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
        async function load(name,docType=name.endsWith('.docx')){
          const bytes=Array.from(fs.readFileSync(path.join(dir,name)));
          return page.evaluate(async ([data,docType])=>{
            const api=window.LiteRustOfficeFormats;
            try{return {ok:true,data:await (docType?api.importDocx(new Uint8Array(data)):api.importXlsx(new Uint8Array(data)))}}
            catch(error){return {ok:false,code:error.code||String(error)}}
          },[bytes,docType]);
        }
        for(const name of ['sample.docx','compressed.docx'])assert.deepEqual(await load(name),{ok:true,data:doc},name);
        for(const name of ['sample.xlsx','compressed.xlsx'])assert.deepEqual(await load(name),{ok:true,data:sheet},name);
        assert.deepEqual(await load('independent.docx'),{ok:true,data:{title:'',blocks:[{kind:'paragraph',runs:[{text:'Независимый & безопасный\t\nАбзац',italic:true}]}]}});
        assert.deepEqual(await load('independent.xlsx'),{ok:true,data:[['','',''],['Независимые строки','',' =5+5 '],['','42.5','']]});
        if(process.argv.includes('--readers')){
          assert.deepEqual(await load('writer.docx'),{ok:true,data:{...doc,blocks:[...doc.blocks,{kind:'paragraph',runs:[{text:'Независимый абзац'}]}]}});
          assert.deepEqual(await load('writer.xlsx'),{ok:true,data:[['Независимо','',''],['','0012','=1+2'],['42','','']]});
        }
        for(const name of ['external.docx','table.docx','xml-doctype.docx','formula.xlsx','hidden.xlsx','sheet2.xlsx','duplicate-cell.xlsx','oversized-row.xlsx','reserved.xlsx','unknown-format.xlsx','unknown-part.docx','corrupt.docx','truncated.xlsx','too-large.docx','hidden-row.xlsx','hyperlink.xlsx','macro.docx','word-lists.docx','word-format.docx','word-off-format.docx','stray-word-text.docx','shared-oob.xlsx','size-mismatch.docx','unlisted-path.xlsx']){
          const result=await load(name);assert.equal(result.ok,false,name);assert.match(result.code,/^[a-z][a-z-]+$/,name);
          const exact={'corrupt.docx':'zip-crc','truncated.xlsx':'invalid-zip','size-mismatch.docx':'zip-size','too-large.docx':'size-limit','external.docx':'unsupported-relationship','xml-doctype.docx':'unsupported-xml'}[name];
          if(exact)assert.equal(result.code,exact,name);
        }
        const bounds=await page.evaluate(async()=>{
          const f=window.LiteRustOfficeFormats;
          const doc={title:'Я'.repeat(256),blocks:[{kind:'paragraph',runs:[{text:'&'.repeat(500000)}]}]};
          const grid=Array.from({length:128},()=>['&'.repeat(2048)]);
          const d=await f.importDocx(f.exportDocx(doc)),s=await f.importXlsx(f.exportXlsx(grid));
          const segmented={title:'',blocks:[{kind:'paragraph',runs:[{text:'a\t'.repeat(165000)}]}]};
          const seg=await f.importDocx(f.exportDocx(segmented));
          const empty=await f.importDocx(f.exportDocx({title:'',blocks:[{kind:'paragraph',runs:[]}]}));
          const newline=await f.importDocx(f.exportDocx({title:'a\r\nb',blocks:[{kind:'paragraph',runs:[{text:'x\r\ny\r',bold:false}]}]}));
          return [JSON.stringify(d)===JSON.stringify(doc),JSON.stringify(s)===JSON.stringify(grid),JSON.stringify(seg)===JSON.stringify(segmented),empty,newline];
        });
        assert.deepEqual(bounds,[true,true,true,{title:'',blocks:[{kind:'paragraph',runs:[]}]},{title:'a\nb',blocks:[{kind:'paragraph',runs:[{text:'x\ny\n'}]}]}]);
        assert.deepEqual(requests,[]);
        console.log('PASS offline stored + compressed + independent Office imports, strict rejected variants, no network');
      }finally{await browser.close();}
    }
  }finally{if(!process.env.OFFICE_FIXTURES_DIR)fs.rmSync(dir,{recursive:true,force:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
