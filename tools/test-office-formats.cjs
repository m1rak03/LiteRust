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
const table = {kind:'table',rows:[
  [{runs:[{text:'Таблица № 71',bold:true}]},{runs:[{text:'Показатель',italic:true}]}],
  [{runs:[{text:'Кот & <овца> 😸'},{text:'\tвторая\nстрока',underline:true}]},{runs:[]}],
  [{runs:[{text:'='}]},{runs:[{text:'0012'}]}]
]};
const tableDoc={title:'Заявление',blocks:[
  {kind:'number',runs:[{text:'До таблицы'}]},table,{kind:'number',runs:[{text:'После таблицы'}]}
]};
const {deflateSync}=require('node:zlib');
const pngSignature=Buffer.from([137,80,78,71,13,10,26,10]);
function pngChunk(type,data){
  const name=Buffer.from(type),payload=Buffer.concat([name,data]);let crc=0xffffffff;
  for(const b of payload){crc^=b;for(let j=0;j<8;j++)crc=(crc>>>1)^(crc&1?0xedb88320:0);}
  const header=Buffer.alloc(4),trailer=Buffer.alloc(4);
  header.writeUInt32BE(data.length);trailer.writeUInt32BE((crc^0xffffffff)>>>0);
  return Buffer.concat([header,payload,trailer]);
}
function pngFixture({width=80,height=48,rgba=true,extra=null,raster='valid',interlace=0,random=false}={}){
  const header=Buffer.alloc(13);header.writeUInt32BE(width);header.writeUInt32BE(height,4);
  header[8]=8;header[9]=rgba?6:2;header[12]=interlace;
  const channels=rgba?4:3,w=random?width:Math.min(width,80),h=random?height:Math.min(height,48),pixels=Buffer.alloc(h*(w*channels+1));
  let seed=0x12345678;
  for(let y=0;y<h;y++)for(let x=0;x<w;x++){
    const pos=y*(w*channels+1)+1+x*channels;
    if(random){
      for(let c=0;c<channels;c++){seed^=seed<<13;seed^=seed>>>17;seed^=seed<<5;pixels[pos+c]=seed&255;}
    }else{
      pixels[pos]=x<w/2?220:30;pixels[pos+1]=x<w/2?43:170;pixels[pos+2]=40;if(rgba)pixels[pos+3]=255;
    }
  }
  if(raster==='filter')pixels[0]=5;
  let data=raster==='invalid'?Buffer.from([0,1,2]):deflateSync(raster==='short'?pixels.subarray(0,-1):pixels);
  if(raster==='trailing')data=Buffer.concat([data,Buffer.from([0])]);
  return Buffer.concat([pngSignature,pngChunk('IHDR',header),...(extra?[pngChunk(extra,Buffer.from('a\\0b'))]:[]),pngChunk('IDAT',data),pngChunk('IEND',Buffer.alloc(0))]);
}
const png=pngFixture(), png2=pngFixture({rgba:false});
const picture={kind:'image',png:png.toString('base64'),alt:'Рисунок & "<кот>"'};
const picture2={kind:'image',png:png2.toString('base64'),alt:'Вторая\tстрока\n2'};
const imageDoc={title:'Документ с изображением',blocks:[{kind:'paragraph',runs:[{text:'Начало изображения'}]},picture,table,picture2,{kind:'paragraph',runs:[{text:'Конец изображения'}]}]};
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
tableparts=read_parts('tables.docx')
table_xml=ET.fromstring(tableparts['word/document.xml'])
table_body=table_xml.find(w('body'))
assert [n.tag for n in table_body]==[w('p'),w('p'),w('tbl'),w('p'),w('sectPr')]
tbl=table_body.find(w('tbl'));trs=tbl.findall(w('tr'))
assert len(trs)==3 and all(len(tr.findall(w('tc')))==2 for tr in trs)
def cell_text(cell):return ''.join(n.text or '' for n in cell.iter(w('t')))
assert cell_text(trs[0][0])=='Таблица № 71' and cell_text(trs[2][1])=='0012'
assert trs[0][0].find('.//'+w('b')) is not None and trs[0][1].find('.//'+w('i')) is not None
assert trs[1][0].find('.//'+w('u')) is not None and trs[1][0].find('.//'+w('tab')) is not None
assert cell_text(trs[1][1])==''
num_ids=[p.find('./'+w('pPr')+'/'+w('numPr')+'/'+w('numId')).attrib[w('val')] for p in table_body.findall(w('p'))[1:]]
assert len(num_ids)==2 and num_ids[0]!=num_ids[1]
make_zip('compressed-tables.docx',tableparts)
imageparts=read_parts('images.docx'); assert imageparts['word/media/image1.png']==(directory/'image1.png').read_bytes()
assert imageparts['word/media/image2.png']==(directory/'image2.png').read_bytes()
root=ET.fromstring(imageparts['word/document.xml'])
ns={'w':W,'wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','a':'http://schemas.openxmlformats.org/drawingml/2006/main','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
draw=root.findall('.//w:drawing/wp:inline',ns); assert len(draw)==2
assert [n.find('wp:docPr',ns).get('descr') for n in draw]==['Рисунок & "<кот>"','Вторая\tстрока\n2']
rels=ET.fromstring(imageparts['word/_rels/document.xml.rels'])
image_rels={r.get('Id'):r.get('Target') for r in rels if r.get('Type').endswith('/image')}
assert set(image_rels.values())=={'media/image1.png','media/image2.png'}
assert [image_rels[n.find('.//a:blip',ns).get('{'+ns['r']+'}embed')] for n in draw]==['media/image1.png','media/image2.png']
make_zip('compressed-images.docx',imageparts)
print('PASS genuine inline DrawingML image relations and byte-exact PNG media')
print('PASS native OOXML table rows/cells and inline marks, document body ordering and list restart')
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
change('image-macro.docx',imageparts,'[Content_Types].xml',b'wordprocessingml.document.main+xml',b'wordprocessingml.document.macroEnabled.main+xml')
change('image-external.docx',imageparts,'word/_rels/document.xml.rels',b'Target="media/image1.png"',b'TargetMode="External" Target="https://example.invalid/image.png"')
change('image-link.docx',imageparts,'word/document.xml',b'r:embed=',b'r:link=')
make_zip('image-anchor.docx',{**imageparts,'word/document.xml':imageparts['word/document.xml'].replace(b'<wp:inline',b'<wp:anchor').replace(b'</wp:inline>',b'</wp:anchor>')})
change('image-nonrect.docx',imageparts,'word/document.xml',b'prst="rect"',b'prst="ellipse"')
change('image-crop.docx',imageparts,'word/document.xml',b'<a:stretch>',b'<a:srcRect l="100"/><a:stretch>')
change('image-rotation.docx',imageparts,'word/document.xml',b'<a:xfrm>',b'<a:xfrm rot="900000">')
for name in ['bad-crc','bad-metadata','bad-raster','bad-filter','bad-size','bad-trailing','bad-zlib-trailing']:
    make_zip('image-'+name+'.docx',{**imageparts,'word/media/image1.png':(directory/(name+'.png')).read_bytes()})
orphan={**imageparts,'word/media/image3.png':imageparts['word/media/image1.png']}
orphan['word/_rels/document.xml.rels']=orphan['word/_rels/document.xml.rels'].replace(b'</Relationships>',b'<Relationship Id="img3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image3.png"/></Relationships>')
make_zip('image-orphan.docx',orphan)
change('image-mime.docx',imageparts,'[Content_Types].xml',b'ContentType="image/png"',b'ContentType="image/jpeg"')
# Repeated references are allowed only within the global block/decoded-byte
# limits; orphan and visually unsupported geometry cannot be silently dropped.
image_tree=ET.fromstring(imageparts['word/document.xml']);body_im=image_tree.find(w('body'))
p_image=next(p for p in body_im if p.find('.//w:drawing',ns) is not None)
for i in range(3,6):
    extra=__import__('copy').deepcopy(p_image);extra.find('.//wp:docPr',ns).set('id',str(i));body_im.insert(len(body_im)-1,extra)
make_zip('image-count.docx',{**imageparts,'word/document.xml':ET.tostring(image_tree,encoding='utf-8')})
image_tree=ET.fromstring(imageparts['word/document.xml'])
for elem in [image_tree.find('.//wp:extent',ns),image_tree.find('.//a:ext',ns)]:
    elem.set('cx','123456')
make_zip('image-geometry.docx',{**imageparts,'word/document.xml':ET.tostring(image_tree,encoding='utf-8')})
image_tree=ET.fromstring(imageparts['word/document.xml'])
image_tree.findall('.//wp:docPr',ns)[1].set('id','1')
make_zip('image-duplicate-id.docx',{**imageparts,'word/document.xml':ET.tostring(image_tree,encoding='utf-8')})
# valid PNG bytes but too much decoded/stored image data per document:
big=(directory/'big-image.png').read_bytes();big_tree=ET.fromstring(imageparts['word/document.xml']);big_body=big_tree.find(w('body'))
for i,p in enumerate([p for p in big_body if p.find('.//w:drawing',ns) is not None]):
    # use extent matching the independent 180x170 raster (96 dpi)
    for n in [p.find('.//wp:extent',ns),p.find('.//a:ext',ns)]:
        n.set('cx',str(180*9525));n.set('cy',str(170*9525))
extra=__import__('copy').deepcopy(next(p for p in big_body if p.find('.//w:drawing',ns) is not None));extra.find('.//wp:docPr',ns).set('id','3');big_body.insert(len(big_body)-1,extra)
make_zip('image-total.docx',{**imageparts,'word/media/image1.png':big,'word/media/image2.png':big,'word/document.xml':ET.tostring(big_tree,encoding='utf-8')})
change('external.docx',docparts,'_rels/.rels',b'Target="word/document.xml"',b'TargetMode="External" Target="https://example.invalid/document.xml"')
change('table.docx',docparts,'word/document.xml',b'<w:body>',b'<w:body><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>')
# Construct merged, nested, multi-paragraph, ragged, noncanonical layout and
# out-of-bounds variants using local table XML from the actual exported file.
def write_table_mutation(name,mutate):
    body=ET.fromstring(tableparts['word/document.xml']);t=body.find('.//'+w('tbl'))
    mutate(t);make_zip(name,{**tableparts,'word/document.xml':ET.tostring(body,encoding='utf-8')})
def first_cell(t):return t.find('./'+w('tr')+'/'+w('tc'))
def first_tcpr(t):return first_cell(t).find(w('tcPr'))
def add_cell_prop(name,value):
    return lambda t:ET.SubElement(first_tcpr(t),w(name),{w('val'):value})
write_table_mutation('table-gridspan.docx',add_cell_prop('gridSpan','2'))
write_table_mutation('table-vmerge.docx',add_cell_prop('vMerge','restart'))
write_table_mutation('table-nested.docx',lambda t:ET.SubElement(first_cell(t),w('tbl')))
write_table_mutation('table-paragraphs.docx',lambda t:ET.SubElement(first_cell(t),w('p')))
write_table_mutation('table-ragged.docx',lambda t:t.findall(w('tr'))[1].remove(t.findall(w('tr'))[1].find(w('tc'))))
write_table_mutation('table-cell-width.docx',lambda t:first_tcpr(t).find(w('tcW')).set(w('w'),'50'))
write_table_mutation('table-layout.docx',lambda t:t.find('./'+w('tblPr')+'/'+w('tblLayout')).set(w('type'),'autofit'))
write_table_mutation('table-cell-shading.docx',lambda t:ET.SubElement(first_tcpr(t),w('shd'),{w('fill'):'000000'}))
def too_many_rows(t):
    import copy
    row=t.findall(w('tr'))[0]
    for _ in range(38):t.append(copy.deepcopy(row))
write_table_mutation('table-rows.docx',too_many_rows)
def too_many_columns(t):
    import copy
    grid=t.find(w('tblGrid'))
    for _ in range(7):grid.append(copy.deepcopy(grid.find(w('gridCol'))))
    for row in t.findall(w('tr')):
        for _ in range(7):row.append(copy.deepcopy(row.find(w('tc'))))
write_table_mutation('table-columns.docx',too_many_columns)
def too_many_runs(t):
    p=first_cell(t).find(w('p'))
    for _ in range(4096):ET.SubElement(p,w('r'))
write_table_mutation('table-runs.docx',too_many_runs)
# Independently written two-by-two plain equal table. No external styles.
base=read_parts('independent.docx')
ind_xml=f'<w:document xmlns:w="{W}"><w:body><w:tbl><w:tblPr><w:tblW w:type="auto" w:w="0"/></w:tblPr><w:tblGrid><w:gridCol w:w="4513"/><w:gridCol w:w="4513"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Здравствуйте</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:rPr><w:i/></w:rPr><w:t>Таблица</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p/></w:tc><w:tc><w:p><w:r><w:t>0012</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>'
make_zip('independent-table.docx',{**base,'word/document.xml':ind_xml})
import copy
too_many=ET.fromstring(ind_xml);body=too_many.find(w('body'));tbl=body.find(w('tbl'))
for _ in range(38):tbl.append(copy.deepcopy(tbl.find(w('tr'))))
for _ in range(12):body.append(copy.deepcopy(tbl))
make_zip('table-total-cells.docx',{**base,'word/document.xml':ET.tostring(too_many,encoding='utf-8')})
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
    dt=Document(directory/'tables.docx')
    assert len(dt.tables)==1 and len(dt.tables[0].rows)==3 and len(dt.tables[0].columns)==2
    assert [[c.text for c in row.cells] for row in dt.tables[0].rows]==[['Таблица № 71','Показатель'],['Кот & <овца> 😸\tвторая\nстрока',''],['=','0012']]
    assert dt.tables[0].cell(0,0).paragraphs[0].runs[0].bold and dt.tables[0].cell(0,1).paragraphs[0].runs[0].italic
    assert dt.tables[0].cell(1,0).paragraphs[0].runs[1].underline
    image_file=Document(directory/'images.docx')
    assert len(image_file.inline_shapes)==2 and len(image_file.tables)==1
    got=[shape._inline.docPr.get('descr') for shape in image_file.inline_shapes]
    assert got==['Рисунок & "<кот>"','Вторая\tстрока\n2']
    assert image_file.inline_shapes[0].width>0 and image_file.inline_shapes[0].height>0
    writer=Document(directory/'sample.docx')
    shape=writer.add_picture(str(directory/'image1.png'));shape._inline.docPr.set('descr','Независимый рисунок')
    writer.save(directory/'writer-image.docx')
    print('PASS python-docx independently reads embedded PNGs and creates own inline PNG')
    # python-docx actually writes a new standard basic equal-column table.
    tw=Document(directory/'sample.docx')
    wt=tw.add_table(rows=2,cols=3)
    wt.cell(0,0).text='Новая таблица';wt.cell(0,1).paragraphs[0].add_run('Жирный').bold=True
    wt.cell(0,2).text='0012';wt.cell(1,0).text='Кот 😸'
    tw.save(directory/'writer-table.docx')
    print('PASS python-docx independently reads and writes embedded Word tables')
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
  vm.runInNewContext(script,{window,TextEncoder,Uint8Array,DataView,ReadableStream,DecompressionStream});
  const api=window.LiteRustOfficeFormats;
  assert(api&&typeof api.exportDocx==='function'&&typeof api.exportXlsx==='function');
  assert(typeof api.importDocx==='function'&&typeof api.importXlsx==='function','Missing Office import entry points');
  assert(typeof api.exportDocxChecked==='function','Missing checked DOCX export for images');
  await assert.rejects(api.importDocx(new Uint8Array(0)),err=>typeof err.code==='string');
  await assert.rejects(api.importXlsx(new Uint8Array(8*1024*1024+1)),err=>typeof err.code==='string');
  const original=JSON.stringify([doc,sheet,tableDoc,imageDoc]);
  const d=Buffer.from(api.exportDocx(doc)), s=Buffer.from(api.exportXlsx(sheet)), t=Buffer.from(api.exportDocx(tableDoc));
  assert.deepEqual(t,Buffer.from(api.exportDocx(tableDoc)));
  assert.deepEqual(d,Buffer.from(await api.exportDocxChecked(doc)));
  assert.deepEqual(t,Buffer.from(await api.exportDocxChecked(tableDoc)));
  assert.throws(()=>api.exportDocx(imageDoc),e=>e.code==='image-validation-required');
  const im=Buffer.from(await api.exportDocxChecked(imageDoc));
  assert.deepEqual(im,Buffer.from(await api.exportDocxChecked(imageDoc)));
  const corrupt=Buffer.from(png);corrupt[corrupt.length-1]^=1;
  const invalidImages={
    'bad-crc':corrupt,'bad-metadata':pngFixture({extra:'tEXt'}),'bad-raster':pngFixture({raster:'invalid'}),
    'bad-filter':pngFixture({raster:'filter'}),'bad-size':pngFixture({raster:'short'}),'bad-trailing':Buffer.concat([png,Buffer.from([0])]),'bad-zlib-trailing':pngFixture({raster:'trailing'})
  };
  for(const b of [...Object.values(invalidImages),pngFixture({width:1025}),pngFixture({interlace:1})])
    await assert.rejects(api.exportDocxChecked({title:'',blocks:[{...picture,png:b.toString('base64')}]}));
  for(const b of [{...picture,png:picture2.png.replace(/=+$/,'')},{...picture,png:'https://example.invalid/a.png'},
    {...picture,alt:'Я'.repeat(257)},{...picture,alt:'x\0y'}]){
    if(b.png===picture.png&&b.alt===picture.alt)continue;
    await assert.rejects(api.exportDocxChecked({title:'',blocks:[b]}));
  }
  await assert.rejects(api.exportDocxChecked({title:'',blocks:Array(5).fill(picture)}));
  const bigImage=pngFixture({width:180,height:170,random:true});
  assert(bigImage.length>90000&&bigImage.length<128*1024);
  const bigPicture={...picture,png:bigImage.toString('base64')};
  const bigDoc={title:'',blocks:[bigPicture,bigPicture]};
  const bigChecked=Buffer.from(await api.exportDocxChecked(bigDoc));
  await assert.rejects(api.exportDocxChecked({title:'',blocks:Array(3).fill(bigPicture)}));
  assert.equal(require('node:crypto').createHash('sha256').update(d).digest('hex'),'05ec5ccfe6463f4e7d6f3135fe7f6f12663be3c90c82970f001c4c9087bb8bec');
  assert.equal(require('node:crypto').createHash('sha256').update(s).digest('hex'),'b52034291763243ea9da181d366ba1a89f2d7a8629119848fc26fa22e145bece');
  assert.deepEqual(d,Buffer.from(api.exportDocx(doc)));
  assert.deepEqual(s,Buffer.from(api.exportXlsx(sheet)));
  assert.equal(JSON.stringify([doc,sheet,tableDoc,imageDoc]),original);
  assert.equal(d.readUInt32LE(0),0x04034b50);assert.equal(s.readUInt32LE(0),0x04034b50);
  const invalidDoc=(value)=>assert.throws(()=>api.exportDocx(value));
  const cell={runs:[]},rect=(r,c)=>({kind:'table',rows:Array.from({length:r},()=>Array(c).fill(cell))});
  for(const block of [rect(0,2),rect(2,0),rect(41,1),rect(1,9),{kind:'table',rows:[[cell],[cell,cell]]},
    {kind:'table',rows:[[null]]},{kind:'table',rows:[[{runs:[],colspan:2}]]},
    {kind:'table',runs:[],rows:[[cell]]},{kind:'table',rows:[[{runs:Array(4097).fill({text:'x'})}]]}])
    invalidDoc({title,blocks:[block]});
  invalidDoc({title,blocks:[rect(40,8),rect(40,8),rect(40,8),rect(9,8)]});
  invalidDoc({title,blocks:[{kind:'paragraph',runs:Array(1)}]});
  invalidDoc({title,blocks:[{kind:'table',rows:[[ {runs:Array(1)} ]]}]});
  invalidDoc({title,blocks:[{kind:'table',rows:[Array(1)]}]});
  invalidDoc({title,blocks:[{kind:'table',rows:[[{runs:Array(4096).fill({text:'x'})}]]},{kind:'paragraph',runs:[{text:'x'}]}]});
  assert.doesNotThrow(()=>api.exportDocx({title,blocks:[rect(40,8),rect(40,8),rect(40,8),rect(8,8)]}));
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
    fs.writeFileSync(path.join(dir,'tables.docx'),t);
    fs.writeFileSync(path.join(dir,'images.docx'),im);
    fs.writeFileSync(path.join(dir,'image1.png'),png);fs.writeFileSync(path.join(dir,'image2.png'),png2);fs.writeFileSync(path.join(dir,'big-image.png'),bigImage);fs.writeFileSync(path.join(dir,'big-images.docx'),bigChecked);
    for(const [name,bytes] of Object.entries(invalidImages))fs.writeFileSync(path.join(dir,name+'.png'),bytes);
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
        const got=await page.evaluate(([doc,sheet,tableDoc])=>[
          window.LiteRustOfficeFormats.exportDocx(doc),window.LiteRustOfficeFormats.exportXlsx(sheet),window.LiteRustOfficeFormats.exportDocx(tableDoc)
        ].map(a=>Array.from(a)),[doc,sheet,tableDoc]);
        assert.deepEqual(Buffer.from(got[0]),d);assert.deepEqual(Buffer.from(got[1]),s);assert.deepEqual(Buffer.from(got[2]),t);assert.deepEqual(requests,[]);
        const checked=await page.evaluate(async doc=>Array.from(await window.LiteRustOfficeFormats.exportDocxChecked(doc)),imageDoc);
        assert.deepEqual(Buffer.from(checked),im);
        const canvasRoundtrip=await page.evaluate(async()=>{
          const c=document.createElement('canvas');c.width=16;c.height=16;
          const ctx=c.getContext('2d');ctx.fillStyle='#d22';ctx.fillRect(0,0,8,16);ctx.fillStyle='#2d8';ctx.fillRect(8,0,8,16);
          const doc={title:'',blocks:[{kind:'image',png:c.toDataURL('image/png').split(',')[1],alt:'Canvas'}]};
          const f=window.LiteRustOfficeFormats;
          const result=await f.importDocx(await f.exportDocxChecked(doc));
          return JSON.stringify(doc)===JSON.stringify(result);
        });
        assert.equal(canvasRoundtrip,true,'actual Chromium canvas PNG must pass checked format');
        console.log('PASS real canvas PNG checked DOCX export/import and preserved pixels/bytes');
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
        for(const name of ['tables.docx','compressed-tables.docx'])assert.deepEqual(await load(name),{ok:true,data:tableDoc},name);
        for(const name of ['images.docx','compressed-images.docx'])assert.deepEqual(await load(name),{ok:true,data:imageDoc},name);
        assert.deepEqual(await load('big-images.docx'),{ok:true,data:bigDoc});
        assert.deepEqual(await load('independent-table.docx'),{ok:true,data:{title:'',blocks:[{kind:'table',rows:[
          [{runs:[{text:'Здравствуйте'}]},{runs:[{text:'Таблица',italic:true}]}],[{runs:[]},{runs:[{text:'0012'}]}]
        ]}]}});
        assert.deepEqual(await load('independent.docx'),{ok:true,data:{title:'',blocks:[{kind:'paragraph',runs:[{text:'Независимый & безопасный\t\nАбзац',italic:true}]}]}});
        assert.deepEqual(await load('independent.xlsx'),{ok:true,data:[['','',''],['Независимые строки','',' =5+5 '],['','42.5','']]});
        if(process.argv.includes('--readers')){
          assert.deepEqual(await load('writer.docx'),{ok:true,data:{...doc,blocks:[...doc.blocks,{kind:'paragraph',runs:[{text:'Независимый абзац'}]}]}});
          assert.deepEqual(await load('writer.xlsx'),{ok:true,data:[['Независимо','',''],['','0012','=1+2'],['42','','']]});
          assert.deepEqual(await load('writer-image.docx'),{ok:true,data:{...doc,blocks:[...doc.blocks,{...picture,alt:'Независимый рисунок'}]}});
          assert.deepEqual(await load('writer-table.docx'),{ok:true,data:{...doc,blocks:[...doc.blocks,{kind:'table',rows:[
            [{runs:[{text:'Новая таблица'}]},{runs:[{text:'Жирный',bold:true}]},{runs:[{text:'0012'}]}],
            [{runs:[{text:'Кот 😸'}]},{runs:[]},{runs:[]}]
          ]}]}});
        }
        for(const name of ['external.docx','table.docx','xml-doctype.docx','formula.xlsx','hidden.xlsx','sheet2.xlsx','duplicate-cell.xlsx','oversized-row.xlsx','reserved.xlsx','unknown-format.xlsx','unknown-part.docx','corrupt.docx','truncated.xlsx','too-large.docx','hidden-row.xlsx','hyperlink.xlsx','macro.docx','word-lists.docx','word-format.docx','word-off-format.docx','stray-word-text.docx','shared-oob.xlsx','size-mismatch.docx','unlisted-path.xlsx','table-gridspan.docx','table-vmerge.docx','table-nested.docx','table-paragraphs.docx','table-ragged.docx','table-cell-width.docx','table-layout.docx','table-cell-shading.docx','table-rows.docx','table-columns.docx','table-runs.docx','table-total-cells.docx','image-macro.docx','image-external.docx','image-link.docx','image-anchor.docx','image-nonrect.docx','image-crop.docx','image-rotation.docx','image-orphan.docx','image-bad-crc.docx','image-bad-metadata.docx','image-bad-raster.docx','image-bad-filter.docx','image-bad-size.docx','image-bad-trailing.docx','image-bad-zlib-trailing.docx','image-mime.docx','image-count.docx','image-geometry.docx','image-duplicate-id.docx','image-total.docx']){
          const result=await load(name);assert.equal(result.ok,false,name);assert.match(result.code,/^[a-z][a-z-]+$/,name);
          const exact={'corrupt.docx':'zip-crc','truncated.xlsx':'invalid-zip','size-mismatch.docx':'zip-size','too-large.docx':'size-limit','external.docx':'unsupported-relationship','xml-doctype.docx':'unsupported-xml','table-total-cells.docx':'size-limit','table-rows.docx':'size-limit','table-columns.docx':'size-limit','table-runs.docx':'size-limit','image-count.docx':'size-limit','image-total.docx':'size-limit'}[name];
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
          const maxCells={title:'',blocks:[40,40,40,8].map(n=>({kind:'table',rows:Array.from({length:n},()=>Array.from({length:8},()=>({runs:[{text:'A'},{text:'Б',bold:true},{text:'C',italic:true},{text:'Д',underline:true}]})))}))};
          const roundtrip=await f.importDocx(f.exportDocx(maxCells));
          return [JSON.stringify(d)===JSON.stringify(doc),JSON.stringify(s)===JSON.stringify(grid),JSON.stringify(seg)===JSON.stringify(segmented),JSON.stringify(roundtrip)===JSON.stringify(maxCells),empty,newline];
        });
        assert.deepEqual(bounds,[true,true,true,true,{title:'',blocks:[{kind:'paragraph',runs:[]}]},{title:'a\nb',blocks:[{kind:'paragraph',runs:[{text:'x\ny\n'}]}]}]);
        assert.deepEqual(requests,[]);
        console.log('PASS offline stored + compressed + independent Office imports, strict rejected variants, no network');
      }finally{await browser.close();}
    }
  }finally{if(!process.env.OFFICE_FIXTURES_DIR)fs.rmSync(dir,{recursive:true,force:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
