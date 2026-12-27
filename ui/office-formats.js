// Local export only. No file I/O, downloads, network, formulas or external relationships.
// The caller chooses a destination and saves these bytes after an explicit user action.
(() => {
  'use strict';
  const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
  const S = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
  const R = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
  const PR = 'http://schemas.openxmlformats.org/package/2006/relationships';
  const CT = 'http://schemas.openxmlformats.org/package/2006/content-types';
  const CORE = 'http://schemas.openxmlformats.org/package/2006/metadata/core-properties';
  const DOC = 'application/vnd.openxmlformats-officedocument.wordprocessingml.';
  const SHEET = 'application/vnd.openxmlformats-officedocument.spreadsheetml.';
  const XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
  const encoder = new TextEncoder();
  const MAX_DOC_BYTES = 512 * 1024;
  const MAX_SHEET_BYTES = 256 * 1024;
  const MAX_OUTPUT_BYTES = 32 * 1024 * 1024;
  const kinds = new Set(['paragraph','heading1','heading2','number','bullet']);

  function error(code) {
    const e = new Error('Office export: ' + code);
    e.code = code;
    throw e;
  }
  function fields(obj, allowed) {
    if (!obj || typeof obj !== 'object' || Array.isArray(obj) ||
        Object.keys(obj).some(k => !allowed.includes(k))) error('unsupported-model');
  }
  function list(v, max) {
    if (!Array.isArray(v)) error('unsupported-model');
    if (v.length > max) error('size-limit');
  }
  function textField(value, maxLength, budget) {
    if (typeof value !== 'string') error('unsupported-model');
    if (value.length > maxLength || value.length > budget.left) error('size-limit');
    if (/[^\u0009\u000a\u000d\u0020-\ud7ff\ue000-\ufffd\u{10000}-\u{10ffff}]/u.test(value)) {
      error('invalid-xml-character');
    }
    budget.left -= encoder.encode(value).length;
    if (budget.left < 0) error('size-limit');
    return value;
  }
  // User data appears only as XML text, never in a name, path, URL or attribute.
  function escapeText(s) {
    return s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('\r','&#13;');
  }
  const crcTable = Uint32Array.from({length:256}, (_, i) => {
    let n = i;
    for (let j=0; j<8; j++) n = (n >>> 1) ^ (n & 1 ? 0xedb88320 : 0);
    return n >>> 0;
  });
  function checksum(bytes) {
    let n = 0xffffffff;
    for (const b of bytes) n = (n >>> 8) ^ crcTable[(n ^ b) & 255];
    return (n ^ 0xffffffff) >>> 0;
  }

  // OPC permits uncompressed ZIP entries. Fixed date and fixed internal paths
  // keep output deterministic, with no browser compressor or native dependency.
  function pack(parts) {
    let localSize=0, directorySize=0;
    const entries = parts.map(([name, xml]) => {
      const path = encoder.encode(name);
      if (xml.length > MAX_OUTPUT_BYTES) error('size-limit');
      const data = encoder.encode(XML + xml);
      const entry = {path, data, crc:checksum(data), offset:localSize};
      localSize += 30 + path.length + data.length;
      directorySize += 46 + path.length;
      if (localSize + directorySize + 22 > MAX_OUTPUT_BYTES) error('size-limit');
      return entry;
    });
    const output = new Uint8Array(localSize + directorySize + 22);
    const v = new DataView(output.buffer);
    const u16 = (p,n) => v.setUint16(p,n,true);
    const u32 = (p,n) => v.setUint32(p,n,true);
    let central = localSize;
    for (const {path,data,crc,offset} of entries) {
      u32(offset,0x04034b50);u16(offset+4,20);u16(offset+12,33);
      u32(offset+14,crc);u32(offset+18,data.length);u32(offset+22,data.length);u16(offset+26,path.length);
      output.set(path,offset+30);output.set(data,offset+30+path.length);
      u32(central,0x02014b50);u16(central+4,20);u16(central+6,20);u16(central+14,33);
      u32(central+16,crc);u32(central+20,data.length);u32(central+24,data.length);u16(central+28,path.length);
      u32(central+42,offset);output.set(path,central+46);central += 46+path.length;
    }
    u32(central,0x06054b50);u16(central+8,entries.length);u16(central+10,entries.length);
    u32(central+12,directorySize);u32(central+16,localSize);
    return output;
  }
  function types(overrides) {
    return '<Types xmlns="'+CT+'"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'+
      '<Default Extension="xml" ContentType="application/xml"/>'+overrides.map(([name,type])=>
        '<Override PartName="/'+name+'" ContentType="'+type+'"/>').join('')+'</Types>';
  }
  function rels(entries) {
    return '<Relationships xmlns="'+PR+'">'+entries.map(([type,target],i)=>
      '<Relationship Id="rId'+(i+1)+'" Type="'+type+'" Target="'+target+'"/>').join('')+'</Relationships>';
  }
  function wordText(s) {
    return s.split(/(\r\n|\r|\n|\t)/).map(part => {
      if (!part) return '';
      if (part === '\t') return '<w:tab/>';
      if (part === '\r\n' || part === '\r' || part === '\n') return '<w:br/>';
      return '<w:t xml:space="preserve">'+escapeText(part)+'</w:t>';
    }).join('');
  }
  function wordRun(run,budget) {
    fields(run,['text','bold','italic','underline']);
    for (const k of ['bold','italic','underline']) {
      if (k in run && typeof run[k] !== 'boolean') error('unsupported-model');
    }
    const text = textField(run.text,MAX_DOC_BYTES,budget);
    const props = (run.bold?'<w:b/>':'')+(run.italic?'<w:i/>':'')+(run.underline?'<w:u w:val="single"/>':'');
    return '<w:r>'+(props?'<w:rPr>'+props+'</w:rPr>':'')+wordText(text)+'</w:r>';
  }
  function wordStyles() {
    const styles = [['Title','Title',40],['Heading1','heading 1',32,0],['Heading2','heading 2',28,1]];
    return '<w:styles xmlns:w="'+W+'"><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>'+
      styles.map(([id,name,size,level])=>'<w:style w:type="paragraph" w:styleId="'+id+'"><w:name w:val="'+name+'"/>'+
        '<w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>'+
        '<w:pPr><w:keepNext/>'+(level===undefined?'':'<w:outlineLvl w:val="'+level+'"/>')+'</w:pPr>'+
        '<w:rPr><w:b/><w:sz w:val="'+size+'"/></w:rPr></w:style>').join('')+'</w:styles>';
  }
  function numbering(instances) {
    const definitions = ['decimal','bullet'].map((fmt,i)=>
      '<w:abstractNum w:abstractNumId="'+i+'"><w:multiLevelType w:val="singleLevel"/><w:lvl w:ilvl="0">'+
      '<w:start w:val="1"/><w:numFmt w:val="'+fmt+'"/><w:lvlText w:val="'+(i?'•':'%1.')+'"/>'+
      '<w:lvlJc w:val="left"/><w:pPr><w:tabs><w:tab w:val="num" w:pos="720"/></w:tabs>'+
      '<w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum>').join('');
    return '<w:numbering xmlns:w="'+W+'">'+definitions+instances.map((kind,i)=>
      '<w:num w:numId="'+(i+1)+'"><w:abstractNumId w:val="'+(kind==='number'?0:1)+'"/>'+
      '<w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>').join('')+'</w:numbering>';
  }
  function exportDocx(doc) {
    fields(doc,['title','blocks']); list(doc.blocks,2048);
    if (!doc.blocks.length) error('unsupported-model');
    const budget={left:MAX_DOC_BYTES};const title=textField(doc.title,512,budget);
    if (encoder.encode(title).length>512) error('size-limit');
    const paras=[], instances=[];let previous='', runCount=0;
    if (title) paras.push('<w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r>'+wordText(title)+'</w:r></w:p>');
    for (const block of doc.blocks) {
      fields(block,['kind','runs']); if (!kinds.has(block.kind)) error('unsupported-model');
      list(block.runs,4096-runCount);runCount+=block.runs.length;
      let prop='';
      if (block.kind==='heading1'||block.kind==='heading2') {
        prop='<w:pStyle w:val="'+(block.kind==='heading1'?'Heading1':'Heading2')+'"/>';
      } else if (block.kind==='bullet'||block.kind==='number') {
        if (previous!==block.kind) instances.push(block.kind);
        prop='<w:numPr><w:ilvl w:val="0"/><w:numId w:val="'+instances.length+'"/></w:numPr>';
      }
      previous=block.kind;
      const runs=[];for(const run of block.runs) runs.push(wordRun(run,budget));
      paras.push('<w:p>'+(prop?'<w:pPr>'+prop+'</w:pPr>':'')+runs.join('')+'</w:p>');
    }
    // Match the native v1 store's compact JSON byte ceiling, not only text size.
    if (encoder.encode(JSON.stringify(doc)).length>MAX_DOC_BYTES) error('size-limit');
    const page='<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>';
    return pack([
      ['[Content_Types].xml',types([['word/document.xml',DOC+'document.main+xml'],['word/styles.xml',DOC+'styles+xml'],
        ['word/numbering.xml',DOC+'numbering+xml'],['docProps/core.xml','application/vnd.openxmlformats-package.core-properties+xml']])],
      ['_rels/.rels',rels([[R+'/officeDocument','word/document.xml'],[PR+'/metadata/core-properties','docProps/core.xml']])],
      ['docProps/core.xml','<cp:coreProperties xmlns:cp="'+CORE+'" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>'+escapeText(title)+'</dc:title></cp:coreProperties>'],
      ['word/document.xml','<w:document xmlns:w="'+W+'"><w:body>'+paras.join('')+page+'</w:body></w:document>'],
      ['word/_rels/document.xml.rels',rels([[R+'/styles','styles.xml'],[R+'/numbering','numbering.xml']])],
      ['word/styles.xml',wordStyles()],['word/numbering.xml',numbering(instances)]
    ]);
  }
  // Exactly one worksheet; input values are LITERAL text, including those
  // starting with '='. The caller must explicitly supply any computed results.
  function exportXlsx(grid) {
    list(grid,128);if (!grid.length) error('unsupported-model');
    const budget={left:MAX_SHEET_BYTES}, rows=[];
    for (let r=0;r<grid.length;r++) {
      const row=grid[r];list(row,26);
      if (!row.length || row.length!==grid[0].length) error('unsupported-model');
      const cells=[];
      for(let c=0;c<row.length;c++){
        const text=textField(row[c],2048,budget);
        // ST_Xstring-reserved spelling is interpreted inconsistently across
        // Excel-compatible readers. Reject it rather than changing user text.
        if (/_x[0-9a-f]{4}_/i.test(text)) error('reserved-xstring-escape');
        cells.push('<c r="'+String.fromCharCode(65+c)+(r+1)+'" t="inlineStr"><is><t xml:space="preserve">'+escapeText(text)+'</t></is></c>');
      }
      rows.push('<row r="'+(r+1)+'">'+cells.join('')+'</row>');
    }
    return pack([
      ['[Content_Types].xml',types([['xl/workbook.xml',SHEET+'sheet.main+xml'],['xl/worksheets/sheet1.xml',SHEET+'worksheet+xml']])],
      ['_rels/.rels',rels([[R+'/officeDocument','xl/workbook.xml']])],
      ['xl/workbook.xml','<workbook xmlns="'+S+'" xmlns:r="'+R+'"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>'],
      ['xl/_rels/workbook.xml.rels',rels([[R+'/worksheet','worksheets/sheet1.xml']])],
      ['xl/worksheets/sheet1.xml','<worksheet xmlns="'+S+'"><sheetData>'+rows.join('')+'</sheetData></worksheet>']
    ]);
  }
  window.LiteRustOfficeFormats = Object.freeze({exportDocx,exportXlsx});
})();
