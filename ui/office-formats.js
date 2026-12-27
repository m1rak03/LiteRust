// Local import/export only. No file I/O, downloads, network, formulas or external relationships.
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
  const TABLE_ROWS=40,TABLE_COLS=8,TABLE_CELLS=1024;
  // Existing A4 section uses 11906 twips minus two one-inch margins.
  const TABLE_WIDTH=9026;
  function tableWidths(cols){
    const base=Math.floor(TABLE_WIDTH/cols),remainder=TABLE_WIDTH%cols;
    return Array.from({length:cols},(_,i)=>base+(i<remainder?1:0));
  }
  function tableProperties(){
    const borders=['top','left','bottom','right','insideH','insideV']
      .map(side=>'<w:'+side+' w:val="single" w:sz="4" w:space="0" w:color="auto"/>').join('');
    return '<w:tblPr><w:tblW w:w="'+TABLE_WIDTH+'" w:type="dxa"/><w:tblBorders>'+borders+
      '</w:tblBorders><w:tblLayout w:type="fixed"/></w:tblPr>';
  }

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
      const data = typeof xml==='string'?encoder.encode(XML+xml):xml;
      if(!(data instanceof Uint8Array))error('unsupported-part');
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
  function types(overrides,images=false) {
    return '<Types xmlns="'+CT+'"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'+
      '<Default Extension="xml" ContentType="application/xml"/>'+(images?'<Default Extension="png" ContentType="image/png"/>':'')+overrides.map(([name,type])=>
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
  const WP='http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing';
  const A='http://schemas.openxmlformats.org/drawingml/2006/main';
  const PIC='http://schemas.openxmlformats.org/drawingml/2006/picture';
  const IMAGE_BYTES=128*1024,ALL_IMAGE_BYTES=256*1024,MAX_IMAGES=4;
  const BASE64='ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  const imagePaths=Array.from({length:MAX_IMAGES},(_,i)=>'word/media/image'+(i+1)+'.png');
  function pngBase64(bytes){
    const groups=[];
    for(let i=0;i<bytes.length;i+=3){
      const a=bytes[i],b=bytes[i+1]||0,c=bytes[i+2]||0;
      groups.push(BASE64[a>>2]+BASE64[((a&3)<<4)|(b>>4)]+
        (i+1<bytes.length?BASE64[((b&15)<<2)|(c>>6)]:'=')+(i+2<bytes.length?BASE64[c&63]:'='));
    }
    return groups.join('');
  }
  function decodePngBase64(text){
    if(typeof text!=='string'||!text.length||text.length%4||text.length>Math.ceil(IMAGE_BYTES/3)*4)error('invalid-png');
    const pad=text.endsWith('==')?2:text.endsWith('=')?1:0,length=text.length/4*3-pad;
    if(length>IMAGE_BYTES)error('size-limit');
    const bytes=new Uint8Array(length);
    for(let i=0,k=0;i<text.length;i+=4){
      const a=BASE64.indexOf(text[i]),b=BASE64.indexOf(text[i+1]);
      const c=text[i+2]==='='?0:BASE64.indexOf(text[i+2]),d=text[i+3]==='='?0:BASE64.indexOf(text[i+3]);
      if(a<0||b<0||c<0||d<0)error('invalid-png');
      bytes[k++]=(a<<2)|(b>>4);
      if(k<length)bytes[k++]=(b<<4)|(c>>2);
      if(k<length)bytes[k++]=(c<<6)|d;
    }
    if(pngBase64(bytes)!==text)error('invalid-png');
    return bytes;
  }
  function pngInfo(bytes){
    const sig=[137,80,78,71,13,10,26,10];
    if(!(bytes instanceof Uint8Array)||bytes.length>IMAGE_BYTES||
      !sig.every((b,i)=>bytes[i]===b))error('invalid-png');
    const v=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
    let pos=8,width=0,height=0,channels=0,ended=false,idat=false,chunks=0,packed=0,dpi=null;
    const metadata=new Set(),data=[];
    while(pos<bytes.length){
      if(++chunks>512||bytes.length-pos<12)error('invalid-png');
      const size=v.getUint32(pos),start=pos+8,end=start+size;
      if(end+4>bytes.length)error('invalid-png');
      const tag=String.fromCharCode(...bytes.subarray(pos+4,start));
      if(checksum(bytes.subarray(pos+4,end))!==v.getUint32(end))error('invalid-png');
      if(!width&&tag!=='IHDR')error('invalid-png');
      if(tag==='IHDR'){
        if(width||size!==13)error('invalid-png');
        width=v.getUint32(start);height=v.getUint32(start+4);
        const color=bytes[start+9];channels=color===2?3:color===6?4:0;
        if(!width||width>1024||!height||height>1024||bytes[start+8]!==8||!channels||
          bytes[start+10]||bytes[start+11]||bytes[start+12])error('invalid-png');
      }else if(tag==='IDAT'){
        idat=true;packed+=size;data.push(bytes.subarray(start,end));
      }else if(tag==='IEND'){
        if(!idat||size!==0||end+4!==bytes.length)error('invalid-png');
        ended=true;break;
      }else{
        const sizes={sRGB:1,gAMA:4,cHRM:32,pHYs:9};
        if(idat||!Object.hasOwn(sizes,tag)||size!==sizes[tag]||metadata.has(tag))error('invalid-png');
        metadata.add(tag);
        if(tag==='sRGB'&&bytes[start]>3||tag==='gAMA'&&v.getUint32(start)===0)error('invalid-png');
        if(tag==='pHYs'){
          const unit=bytes[start+8];if(unit>1)error('invalid-png');
          if(unit===1){
            const x=Math.round(v.getUint32(start)*0.0254),y=Math.round(v.getUint32(start+4)*0.0254);
            if(x&&x===y)dpi=x;
          }
        }
      }
      pos=end+4;
    }
    if(!ended||!packed)error('invalid-png');
    return {bytes,width,height,channels,data,packed,dpi};
  }
  async function verifyPngRaster(info){
    const data=new Uint8Array(info.packed);let pos=0;
    for(const part of info.data){data.set(part,pos);pos+=part.length;}
    const stride=info.width*info.channels+1,size=stride*info.height;
    let raw;
    try{raw=await inflate(data,size,'deflate');}catch(e){
      if(e?.code==='compression-unavailable')throw e;error('invalid-png-raster');
    }
    for(let i=0;i<raw.length;i+=stride)if(raw[i]>4)error('invalid-png-raster');
  }
  function imageExtent(info){
    const cx=info.width*9525,cy=info.height*9525;
    const scale=Math.min(1,TABLE_WIDTH*635/cx,(16838-2880)*635/cy);
    return [Math.round(cx*scale),Math.round(cy*scale)];
  }
  function escapedAttr(text){
    return escapeText(text).replaceAll('"','&quot;').replaceAll('\n','&#10;').replaceAll('\t','&#9;');
  }
  function drawingXml(info,index,alt){
    const [cx,cy]=imageExtent(info),x=' cx="'+cx+'" cy="'+cy+'"';
    return '<w:p><w:r><w:drawing><wp:inline xmlns:wp="'+WP+'" xmlns:a="'+A+'" xmlns:pic="'+PIC+'" xmlns:r="'+R+
      '" distT="0" distB="0" distL="0" distR="0"><wp:extent'+x+'/><wp:effectExtent l="0" t="0" r="0" b="0"/>'+
      '<wp:docPr id="'+index+'" name="Image '+index+'" descr="'+escapedAttr(alt)+'"/>'+
      '<wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic>'+
      '<a:graphicData uri="'+PIC+'"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="image'+index+
      '.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId'+(index+2)+
      '"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext'+
      x+'/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>'+
      '</wp:inline></w:drawing></w:r></w:p>';
  }

  function makeDocx(doc,checkedImages) {
    fields(doc,['title','blocks']); list(doc.blocks,2048);
    if (!doc.blocks.length) error('unsupported-model');
    const budget={left:MAX_DOC_BYTES};const title=textField(doc.title,512,budget);
    if (encoder.encode(title).length>512) error('size-limit');
    const paras=[], instances=[],images=[];let previous='', runCount=0,cellCount=0,imageBytes=0;
    if (title) paras.push('<w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r>'+wordText(title)+'</w:r></w:p>');
    function renderRuns(runs){
      list(runs,4096-runCount);runCount+=runs.length;
      const output=[];for(const run of runs)output.push(wordRun(run,budget));return output.join('');
    }
    for (const block of doc.blocks) {
      if(block?.kind==='image'){
        if(!checkedImages)error('image-validation-required');
        fields(block,['kind','png','alt']);
        textField(block.alt,512,budget);if(encoder.encode(block.alt).length>512)error('size-limit');
        const info=pngInfo(decodePngBase64(block.png));imageBytes+=info.bytes.length;
        if(images.length>=MAX_IMAGES||imageBytes>ALL_IMAGE_BYTES)error('size-limit');
        images.push(info);checkedImages.push(info);paras.push(drawingXml(info,images.length,block.alt));
        previous='image';continue;
      }
      if(block?.kind==='table'){
        fields(block,['kind','rows']);list(block.rows,TABLE_ROWS);
        if(!block.rows.length)error('unsupported-model');
        list(block.rows[0],TABLE_COLS);const cols=block.rows[0].length;
        if(!cols)error('unsupported-model');
        cellCount+=block.rows.length*cols;if(cellCount>TABLE_CELLS)error('size-limit');
        const widths=tableWidths(cols),rows=[];
        for(const row of block.rows){
          list(row,TABLE_COLS);if(row.length!==cols)error('unsupported-model');
          const cells=[];
          for(const [i,cell] of row.entries()){
            fields(cell,['runs']);
            cells.push('<w:tc><w:tcPr><w:tcW w:w="'+widths[i]+'" w:type="dxa"/></w:tcPr><w:p>'+
              renderRuns(cell.runs)+'</w:p></w:tc>');
          }
          rows.push('<w:tr>'+cells.join('')+'</w:tr>');
        }
        paras.push('<w:tbl>'+tableProperties()+'<w:tblGrid>'+
          widths.map(width=>'<w:gridCol w:w="'+width+'"/>').join('')+'</w:tblGrid>'+rows.join('')+'</w:tbl>');
        previous='table';continue;
      }
      fields(block,['kind','runs']); if (!kinds.has(block.kind)) error('unsupported-model');
      let prop='';
      if (block.kind==='heading1'||block.kind==='heading2') {
        prop='<w:pStyle w:val="'+(block.kind==='heading1'?'Heading1':'Heading2')+'"/>';
      } else if (block.kind==='bullet'||block.kind==='number') {
        if (previous!==block.kind) instances.push(block.kind);
        prop='<w:numPr><w:ilvl w:val="0"/><w:numId w:val="'+instances.length+'"/></w:numPr>';
      }
      previous=block.kind;
      paras.push('<w:p>'+(prop?'<w:pPr>'+prop+'</w:pPr>':'')+renderRuns(block.runs)+'</w:p>');
    }
    // Match the native v2 store's compact JSON byte ceiling, not only text size.
    if (encoder.encode(JSON.stringify(doc)).length>MAX_DOC_BYTES) error('size-limit');
    const page='<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>';
    return pack([
      ['[Content_Types].xml',types([['word/document.xml',DOC+'document.main+xml'],['word/styles.xml',DOC+'styles+xml'],
        ['word/numbering.xml',DOC+'numbering+xml'],['docProps/core.xml','application/vnd.openxmlformats-package.core-properties+xml']],images.length>0)],
      ['_rels/.rels',rels([[R+'/officeDocument','word/document.xml'],[PR+'/metadata/core-properties','docProps/core.xml']])],
      ['docProps/core.xml','<cp:coreProperties xmlns:cp="'+CORE+'" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>'+escapeText(title)+'</dc:title></cp:coreProperties>'],
      ['word/document.xml','<w:document xmlns:w="'+W+'"><w:body>'+paras.join('')+page+'</w:body></w:document>'],
      ['word/_rels/document.xml.rels',rels([[R+'/styles','styles.xml'],[R+'/numbering','numbering.xml'],
        ...images.map((_,i)=>[R+'/image','media/image'+(i+1)+'.png'])])],
      ['word/styles.xml',wordStyles()],['word/numbering.xml',numbering(instances)],
      ...images.map((info,i)=>[imagePaths[i],info.bytes])
    ]);
  }
  function exportDocx(doc){return makeDocx(doc,null);}
  async function exportDocxChecked(doc){
    // The archive and PNG copies are constructed synchronously from the
    // selected model. Nothing is returned until every raster has been checked.
    const images=[],bytes=makeDocx(doc,images);
    for(const info of images)await verifyPngRaster(info);
    return bytes;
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
  // Restricted OPC input profile. Nothing is extracted to disk or loaded as
  // HTML: only bounded bytes of explicitly selected files become local models.
  const MAX_IMPORT = 8 * 1024 * 1024;
  const XMLNS = 'http://www.w3.org/2000/xmlns/';
  const XMLNS_XML = 'http://www.w3.org/XML/1998/namespace';
  const DC = 'http://purl.org/dc/elements/1.1/';
  const APP = 'http://schemas.openxmlformats.org/officeDocument/2006/extended-properties';
  const CORE_TYPE = 'application/vnd.openxmlformats-package.core-properties+xml';
  const APP_TYPE = 'application/vnd.openxmlformats-officedocument.extended-properties+xml';
  function reject(code) {
    const e = new Error('Office import: ' + code);e.code=code;throw e;
  }
  function requireImport(condition,code='unsupported-feature') {if(!condition)reject(code);}
  async function inflate(data, size, format='deflate-raw') {
    if(typeof DecompressionStream!=='function')reject('compression-unavailable');
    let offset=0, written=0;
    const output=new Uint8Array(size);
    // Small input chunks limit the transform's buffered expanded output as
    // well as the overall entry/file budgets verified by unpack().
    const source=new ReadableStream({pull(controller){
      if(offset===data.length){controller.close();return;}
      const next=Math.min(offset+4096,data.length);
      controller.enqueue(data.subarray(offset,next));offset=next;
    }});
    let reader;
    try{
      reader=source.pipeThrough(new DecompressionStream(format)).getReader();
      while(true){
        const {done,value}=await reader.read();if(done)break;
        if(value.length>size-written){await reader.cancel();reject('zip-size');}
        output.set(value,written);written+=value.length;
      }
      requireImport(written===size,'zip-size');return output;
    }catch(e){if(e?.code)throw e;reject('zip-compression');}
    finally{reader?.releaseLock();}
  }
  async function unpack(input, allowedPaths) {
    requireImport(input instanceof Uint8Array,'invalid-input');
    requireImport(input.byteLength<=MAX_IMPORT,'size-limit');
    requireImport(input.byteLength>=22,'invalid-zip');
    // Copy before async inflation; caller edits cannot move the selected source.
    const data=new Uint8Array(input), v=new DataView(data.buffer);
    const end=data.length-22;
    const u16=p=>v.getUint16(p,true),u32=p=>v.getUint32(p,true);
    requireImport(u32(end)===0x06054b50&&u16(end+20)===0,'invalid-zip');
    const count=u16(end+10), size=u32(end+12), start=u32(end+16);
    requireImport(u16(end+4)===0&&u16(end+6)===0&&u16(end+8)===count&&
      count>0&&count<=allowedPaths.size&&start+size===end,'invalid-zip');
    const entries=new Map();let cursor=start,total=0;
    for(let i=0;i<count;i++){
      requireImport(cursor+46<=end&&u32(cursor)===0x02014b50,'invalid-zip');
      const flags=u16(cursor+8),method=u16(cursor+10),crc=u32(cursor+16),packed=u32(cursor+20),raw=u32(cursor+24);
      const nameLength=u16(cursor+28),extra=u16(cursor+30),comment=u16(cursor+32),offset=u32(cursor+42);
      // No ZIP64, encryption, data descriptors, unknown extra fields or disk spanning.
      requireImport(u16(cursor+6)<=20&&u16(cursor+34)===0&&(flags&~(method===8?0x806:0x800))===0&&
        (method===0||method===8)&&extra===0&&comment===0&&nameLength>0&&nameLength<=80&&
        cursor+46+nameLength<=end,'unsupported-zip');
      const name=String.fromCharCode(...data.subarray(cursor+46,cursor+46+nameLength));
      requireImport(allowedPaths.has(name)&&!entries.has(name),'unsupported-part');
      requireImport(raw<=MAX_IMPORT&&packed<=MAX_IMPORT&&(total+=raw)<=MAX_IMPORT,'size-limit');
      requireImport(offset+30<=start&&u32(offset)===0x04034b50&&u16(offset+4)<=20&&
        u16(offset+6)===flags&&u16(offset+8)===method&&u32(offset+14)===crc&&
        u32(offset+18)===packed&&u32(offset+22)===raw&&u16(offset+26)===nameLength&&
        u16(offset+28)===0,'invalid-zip');
      const body=offset+30+nameLength, stop=body+packed;
      requireImport(stop<=start&&name===String.fromCharCode(...data.subarray(offset+30,body))&&
        (method!==0||packed===raw),'invalid-zip');
      entries.set(name,{offset,body,stop,raw,crc,method});
      cursor+=46+nameLength;
    }
    requireImport(cursor===end,'invalid-zip');
    let position=0;
    for(const part of [...entries.values()].sort((a,b)=>a.offset-b.offset)){
      requireImport(part.offset===position,'invalid-zip');position=part.stop;
    }
    requireImport(position===start,'invalid-zip');
    const result=new Map();
    for(const [name,{body,stop,raw,crc,method}] of entries){
      const packed=data.subarray(body,stop);
      const bytes=method===0?packed:await inflate(packed,raw);
      requireImport(checksum(bytes)===crc,'zip-crc');result.set(name,bytes);
    }
    return result;
  }

  function xml(source, budget={left:550000}) {
    // DOMParser is only used in XML mode, with no DTD/PI, no attachment to the
    // live DOM, no entity declarations or external resource references.
    const rest=source.replace(/^<\?xml version=(["'])1\.0\1(?: encoding=(["'])UTF-8\2)?(?: standalone=(["'])(?:yes|no)\3)?\s*\?>/i,'');
    requireImport(!rest.includes('<!')&&!rest.includes('<?'),'unsupported-xml');
    let at=0;
    while((at=rest.indexOf('<',at))!==-1){if(--budget.left<0)reject('size-limit');at++;}
    if(typeof DOMParser!=='function')reject('xml-unavailable');
    const parsed=new DOMParser().parseFromString(source,'application/xml');
    requireImport(!parsed.doctype&&parsed.documentElement&&!parsed.getElementsByTagName('parsererror').length,'invalid-xml');
    const root=parsed.documentElement,stack=[[root,1]];
    while(stack.length){
      const [node,depth]=stack.pop();requireImport(depth<=64,'size-limit');
      for(const child of node.children)stack.push([child,depth+1]);
    }
    return root;
  }
  const is=(n,ns,name)=>!!n&&n.namespaceURI===ns&&n.localName===name;
  function elements(node) {
    requireImport(!!node,'invalid-xml');
    requireImport([...node.childNodes].every(n=>n.nodeType===1||(n.nodeType===3&&/^[\t\n\r ]*$/.test(n.data))),'unsupported-xml');
    return [...node.children];
  }
  function attr(node,name,ns=null){return node.getAttributeNS(ns,name);}
  const key=(ns,n)=>String(ns||'')+'|'+n;
  function attributes(node,allowed=[],ns=null) {
    const names=new Set(allowed.map(n=>Array.isArray(n)?key(n[0],n[1]):key(ns,n)));
    requireImport([...node.attributes].every(a=>a.namespaceURI===XMLNS||names.has(key(a.namespaceURI,a.localName))));
  }
  function only(node,ns,name,allowed=[]) {
    requireImport(is(node,ns,name));attributes(node,allowed);return elements(node);
  }
  function unique(children,ns,name,required=false) {
    const found=children.filter(x=>is(x,ns,name));
    requireImport(found.length<2&&(!required||found.length===1));
    return found[0]||null;
  }
  function whitelist(children,ns,names) {
    requireImport(children.every(x=>x.namespaceURI===ns&&names.includes(x.localName)));
  }
  function leaf(node,allowSpace=true) {
    attributes(node,allowSpace?[[XMLNS_XML,'space']]:[]);
    const space=attr(node,'space',XMLNS_XML);
    requireImport(space===null||space==='preserve'||space==='default');
    requireImport([...node.childNodes].every(n=>n.nodeType===3));
    return node.textContent;
  }
  function canonical(node) {
    const attrs=[...node.attributes].filter(a=>a.namespaceURI!==XMLNS)
      .map(a=>[key(a.namespaceURI,a.localName),a.value]).sort((a,b)=>a[0]<b[0]?-1:a[0]>b[0]?1:0);
    return [node.namespaceURI,node.localName,attrs,elements(node).map(canonical)];
  }
  function sameTree(a,b){return JSON.stringify(canonical(a))===JSON.stringify(canonical(b));}
  function parseNumber(value,max) {
    requireImport(typeof value==='string'&&/^(?:0|[1-9][0-9]{0,8})$/.test(value)&&Number(value)<=max,'size-limit');
    return Number(value);
  }

  const DOC_PARTS=new Map([
    ['word/document.xml',DOC+'document.main+xml'],['word/styles.xml',DOC+'styles+xml'],
    ['word/numbering.xml',DOC+'numbering+xml'],['docProps/core.xml',CORE_TYPE],...imagePaths.map(p=>[p,'image/png'])
  ]);
  const SHEET_PARTS=new Map([
    ['xl/workbook.xml',SHEET+'sheet.main+xml'],['xl/worksheets/sheet1.xml',SHEET+'worksheet+xml'],
    ['xl/sharedStrings.xml',SHEET+'sharedStrings+xml'],['xl/styles.xml',SHEET+'styles+xml'],
    ['xl/theme/theme1.xml','application/vnd.openxmlformats-officedocument.theme+xml'],
    ['docProps/core.xml',CORE_TYPE],['docProps/app.xml',APP_TYPE]
  ]);
  // Validate every named part, content type and relationship using a finite
  // allowlist. No external URLs are resolved, no archive entry can be a path.
  async function opc(bytes,types,relPaths) {
    const allowed=new Set(['[Content_Types].xml',...types.keys(),...relPaths]);
    const parts=await unpack(bytes,allowed), out=new Map();
    const decoder=new TextDecoder('utf-8',{fatal:true}), budget={left:550000};
    for(const [name,part] of parts){
      if(types.get(name)==='image/png'){out.set(name,part);continue;}
      let source;try{source=decoder.decode(part);}catch{reject('invalid-xml');}
      out.set(name,xml(source,budget));
    }
    const ct=only(out.get('[Content_Types].xml'),CT,'Types');
    const overrides=new Set(),defaults=new Set();
    for(const part of ct){
      if(is(part,CT,'Default')){
        attributes(part,['Extension','ContentType']);requireImport(!elements(part).length);
        const ext=attr(part,'Extension'),type=attr(part,'ContentType');
        requireImport(!defaults.has(ext)&&(
          ext==='rels'&&type==='application/vnd.openxmlformats-package.relationships+xml'||
          ext==='xml'&&type==='application/xml'||
          ext==='png'&&type==='image/png'&&imagePaths.some(p=>types.has(p)&&parts.has(p))));
        defaults.add(ext);
      }else{
        requireImport(is(part,CT,'Override'));
        attributes(part,['PartName','ContentType']);requireImport(!elements(part).length);
        const name=attr(part,'PartName'),type=attr(part,'ContentType');
        requireImport(name?.startsWith('/')&&parts.has(name.slice(1))&&types.get(name.slice(1))===type&&!overrides.has(name.slice(1)));
        overrides.add(name.slice(1));
      }
    }
    requireImport(defaults.has('rels'));
    for(const path of parts.keys())if(types.has(path))requireImport(overrides.has(path)||types.get(path)==='image/png'&&defaults.has('png'));
    return out;
  }
  function relationships(parts,path,base,rules,required) {
    const ids=new Map(), seen=new Set(), root=parts.get(path);
    if(!root){requireImport(!required&&!rules.some(([p])=>parts.has(p)));return ids;}
    for(const rel of only(root,PR,'Relationships')){
      requireImport(is(rel,PR,'Relationship'));
      attributes(rel,['Id','Type','Target','TargetMode']);requireImport(!elements(rel).length);
      const id=attr(rel,'Id'),type=attr(rel,'Type'),target=attr(rel,'Target'),mode=attr(rel,'TargetMode');
      requireImport(id&&/^[A-Za-z_][A-Za-z0-9_.-]{0,63}$/.test(id)&&!ids.has(id)&&
        (mode===null||mode==='Internal'),'unsupported-relationship');
      const rule=rules.find(([p,t])=>t===type&&(target==='/'+p||p.startsWith(base)&&target===p.slice(base.length)));
      requireImport(rule&&parts.has(rule[0])&&!seen.has(rule[0]),'unsupported-relationship');
      ids.set(id,rule[0]);seen.add(rule[0]);
    }
    for(const [p] of rules)if(parts.has(p))requireImport(seen.has(p),'unsupported-relationship');
    return ids;
  }

  function readWordRun(node) {
    const children=only(node,W,'r');
    whitelist(children,W,['rPr','t','tab','br','cr']);
    const props=unique(children,W,'rPr'),run={text:''},chunks=[];
    let chars=0;
    if(props){
      requireImport(children[0]===props);
      attributes(props);const n=elements(props);whitelist(n,W,['b','i','u']);
      for(const [name,field] of [['b','bold'],['i','italic'],['u','underline']]){
        const p=unique(n,W,name);if(!p)continue;
        attributes(p,['val'],W);requireImport(!elements(p).length);
        const val=attr(p,'val',W);
        if(name==='u'){
          requireImport(val==='single');run[field]=true;
        }else{
          // Explicit off may override inherited heading styling; the v1
          // model/exporter cannot represent that override without loss.
          requireImport([null,'true','1','on'].includes(val));run[field]=true;
        }
      }
    }
    for(const n of children){
      if(n===props)continue;
      let text;
      if(is(n,W,'t'))text=leaf(n);
      else{attributes(n);requireImport(!elements(n).length);text=is(n,W,'tab')?'\t':'\n';}
      chars+=text.length;requireImport(chars<=MAX_DOC_BYTES,'size-limit');chunks.push(text);
    }
    run.text=chunks.join('');return run;
  }
  function readRuns(nodes,prop,budget,counts,max=4096){
    const runs=[];
    for(const node of nodes){
      if(node===prop)continue;
      requireImport(++counts.runs<=max,'size-limit');
      const run=readWordRun(node);textField(run.text,MAX_DOC_BYTES,budget);runs.push(run);
    }
    return runs;
  }
  function basicTableProperties(props){
    if(!props)return 'default';
    if(sameTree(props,xml('<w:root xmlns:w="'+W+'">'+tableProperties()+'</w:root>').firstElementChild))return 'fixed';
    // Also accept the simple unstyled, equal-column table emitted by
    // python-docx. Its standard auto width/look do not encode custom styling
    // in the restricted Word style profile used here.
    const children=only(props,W,'tblPr');
    if(!children.length)return 'default';
    const auto=xml('<w:tblW xmlns:w="'+W+'" w:type="auto" w:w="0"/>');
    requireImport(children.length<=2&&sameTree(children[0],auto));
    if(children.length===2){
      const look=xml('<w:tblLook xmlns:w="'+W+'" w:firstColumn="1" w:firstRow="1" w:lastColumn="0" w:lastRow="0" w:noHBand="0" w:noVBand="1" w:val="04A0"/>');
      requireImport(sameTree(children[1],look));
    }
    return 'default';
  }
  function readWordTable(table,styles,budget,counts){
    const children=only(table,W,'tbl');
    whitelist(children,W,['tblPr','tblGrid','tr']);
    const props=unique(children,W,'tblPr'),grid=unique(children,W,'tblGrid',true);
    requireImport(children[props?1:0]===grid&&(!props||children[0]===props));
    const mode=basicTableProperties(props),cols=only(grid,W,'tblGrid');
    requireImport(cols.length>=1&&cols.length<=TABLE_COLS,'size-limit');
    const expected=tableWidths(cols.length),rounded=Math.round(TABLE_WIDTH/cols.length);
    const widths=cols.map(n=>{
      requireImport(is(n,W,'gridCol'));attributes(n,['w'],W);requireImport(!elements(n).length);
      return parseNumber(attr(n,'w',W),TABLE_WIDTH);
    });
    requireImport(widths.every((w,i)=>w===expected[i])||
      mode==='default'&&widths.every(w=>w===rounded));
    const rows=children.slice(props?2:1);
    requireImport(rows.length>=1&&rows.length<=TABLE_ROWS,'size-limit');
    counts.cells+=rows.length*cols.length;requireImport(counts.cells<=TABLE_CELLS,'size-limit');
    return {kind:'table',rows:rows.map(row=>{
      const cells=only(row,W,'tr');requireImport(cells.length===cols.length);
      return cells.map((cell,i)=>{
        const items=only(cell,W,'tc'),tcPr=unique(items,W,'tcPr');
        requireImport(items.length===(tcPr?2:1)&&(!tcPr||items[0]===tcPr));
        if(tcPr){
          attributes(tcPr);const features=elements(tcPr);
          requireImport(features.length<=1);
          if(features.length){
            const size=features[0];
            requireImport(is(size,W,'tcW'));attributes(size,['w','type'],W);
            requireImport(!elements(size).length&&attr(size,'type',W)==='dxa'&&
              parseNumber(attr(size,'w',W),TABLE_WIDTH)===widths[i]);
          }
        }
        const p=only(items.at(-1),W,'p');whitelist(p,W,['pPr','r']);
        const prop=unique(p,W,'pPr');
        if(prop){
          requireImport(p[0]===prop);attributes(prop);
          const pp=elements(prop);requireImport(pp.length<=1);
          if(pp.length){
            requireImport(styles&&is(pp[0],W,'pStyle'));attributes(pp[0],['val'],W);
            requireImport(attr(pp[0],'val',W)==='Normal'&&!elements(pp[0]).length);
          }
        }
        return {runs:readRuns(p,prop,budget,counts)};
      });
    })};
  }
  function exactChildren(node,ns,name,spec,attrs=[]){
    const children=only(node,ns,name,attrs);
    requireImport(children.length===spec.length&&spec.every(([n,s],i)=>is(children[i],n,s)));
    return children;
  }
  function emptyNode(node,ns,name,attrs=[]){
    requireImport(only(node,ns,name,attrs).length===0);return node;
  }
  function pictureExtent(node,ns,name){
    emptyNode(node,ns,name,['cx','cy']);
    const cx=parseNumber(attr(node,'cx'),150000000),cy=parseNumber(attr(node,'cy'),150000000);
    requireImport(cx>0&&cy>0);return [cx,cy];
  }
  function matchingExtent(got,info){
    const fitted=imageExtent(info),dpi=info.dpi||72;
    // A standalone python-docx picture uses native size (PNG DPI or 72).
    // Other user-selected sizing/cropping is not represented by our model.
    const natural=[info.width*914400/dpi,info.height*914400/dpi];
    return [fitted,natural].some(pair=>pair.every((v,i)=>Math.abs(v-got[i])<=1));
  }
  function readWordPicture(paragraph,links,pictures,used,ids,budget,counts){
    const [run]=exactChildren(paragraph,W,'p',[[W,'r']]);
    const [drawing]=exactChildren(run,W,'r',[[W,'drawing']]);
    const [inline]=exactChildren(drawing,W,'drawing',[[WP,'inline']]);
    const pieces=only(inline,WP,'inline',['distT','distB','distL','distR']);
    requireImport(['distT','distB','distL','distR'].every(k=>[null,'0'].includes(attr(inline,k))));
    const extent=pictureExtent(pieces[0],WP,'extent');
    let cursor=1;
    if(is(pieces[cursor],WP,'effectExtent')){
      const effect=emptyNode(pieces[cursor++],WP,'effectExtent',['l','t','r','b']);
      requireImport(['l','t','r','b'].every(k=>attr(effect,k)==='0'));
    }
    const docPr=emptyNode(pieces[cursor++],WP,'docPr',['id','name','descr']);
    const id=parseNumber(attr(docPr,'id'),999999999);
    requireImport(id>0&&!ids.has(id)&&attr(docPr,'name')?.length>0&&attr(docPr,'name').length<=256);
    ids.add(id);
    const alt=attr(docPr,'descr')??'';
    textField(alt,512,budget);requireImport(encoder.encode(alt).length<=512,'size-limit');
    if(is(pieces[cursor],WP,'cNvGraphicFramePr')){
      const locks=only(pieces[cursor++],WP,'cNvGraphicFramePr');
      requireImport(locks.length<=1);
      if(locks.length)requireImport(attr(emptyNode(locks[0],A,'graphicFrameLocks',['noChangeAspect']),'noChangeAspect')==='1');
    }
    requireImport(pieces.length===cursor+1);
    const [graphicData]=exactChildren(pieces[cursor],A,'graphic',[[A,'graphicData']]);
    const [pic]=exactChildren(graphicData,A,'graphicData',[[PIC,'pic']],['uri']);
    requireImport(attr(graphicData,'uri')===PIC);
    const [nv,blipFill,spPr]=exactChildren(pic,PIC,'pic',[[PIC,'nvPicPr'],[PIC,'blipFill'],[PIC,'spPr']]);
    const [cNvPr,cNvPicPr]=exactChildren(nv,PIC,'nvPicPr',[[PIC,'cNvPr'],[PIC,'cNvPicPr']]);
    emptyNode(cNvPr,PIC,'cNvPr',['id','name','descr']);parseNumber(attr(cNvPr,'id'),999999999);
    requireImport(attr(cNvPr,'name')?.length>0&&attr(cNvPr,'name').length<=256&&[null,alt].includes(attr(cNvPr,'descr')));
    emptyNode(cNvPicPr,PIC,'cNvPicPr');
    const [blip,stretch]=exactChildren(blipFill,PIC,'blipFill',[[A,'blip'],[A,'stretch']]);
    emptyNode(blip,A,'blip',[[R,'embed']]);
    const path=links.get(attr(blip,'embed',R)),info=pictures.get(path);
    requireImport(info,'unsupported-relationship');
    const [fill]=exactChildren(stretch,A,'stretch',[[A,'fillRect']]);emptyNode(fill,A,'fillRect');
    const [xfrm,geom]=exactChildren(spPr,PIC,'spPr',[[A,'xfrm'],[A,'prstGeom']]);
    const [off,ext]=exactChildren(xfrm,A,'xfrm',[[A,'off'],[A,'ext']]);
    emptyNode(off,A,'off',['x','y']);requireImport(attr(off,'x')==='0'&&attr(off,'y')==='0');
    const ext2=pictureExtent(ext,A,'ext');requireImport(ext2.every((v,i)=>v===extent[i])&&matchingExtent(extent,info));
    const options=only(geom,A,'prstGeom',['prst']);requireImport(attr(geom,'prst')==='rect'&&options.length<=1);
    if(options.length)emptyNode(options[0],A,'avLst');
    requireImport(++counts.images<=MAX_IMAGES&&(counts.imageBytes+=info.bytes.length)<=ALL_IMAGE_BYTES,'size-limit');
    used.add(path);return {kind:'image',png:pngBase64(info.bytes),alt};
  }

  async function importDocx(bytes) {
    const parts=await opc(bytes,DOC_PARTS,['_rels/.rels','word/_rels/document.xml.rels']);
    relationships(parts,'_rels/.rels','',[
      ['word/document.xml',R+'/officeDocument'],['docProps/core.xml',PR+'/metadata/core-properties']
    ],true);
    const links=relationships(parts,'word/_rels/document.xml.rels','word/',[
      ['word/styles.xml',R+'/styles'],['word/numbering.xml',R+'/numbering'],
      ...imagePaths.map(p=>[p,R+'/image'])
    ],false);
    const pictures=new Map(),usedImages=new Set(),imageIds=new Set();let storedImageBytes=0;
    for(const path of imagePaths){
      if(!parts.has(path))continue;
      const info=pngInfo(parts.get(path));
      requireImport((storedImageBytes+=info.bytes.length)<=ALL_IMAGE_BYTES,'size-limit');
      pictures.set(path,info);
    }
    for(const info of pictures.values())await verifyPngRaster(info);
    const docChildren=only(parts.get('word/document.xml'),W,'document');
    requireImport(docChildren.length===1&&is(docChildren[0],W,'body'));
    attributes(docChildren[0]);
    const children=elements(docChildren[0]), styles=parts.get('word/styles.xml'), nums=parts.get('word/numbering.xml');
    if(styles)requireImport(sameTree(styles,xml(wordStyles())));
    const numIds=new Map();
    if(nums)for(const n of only(nums,W,'numbering')){
      if(!is(n,W,'num'))continue;
      const id=parseNumber(attr(n,'numId',W),2048);
      const def=unique(elements(n),W,'abstractNumId',true);
      requireImport(!numIds.has(id));numIds.set(id,attr(def,'val',W));
    }
    const sections=children.filter(n=>is(n,W,'sectPr'));
    requireImport(sections.length<=1&&(!sections.length||sections[0]===children.at(-1)));
    if(sections.length){
      // The editor does not store arbitrary section/layout data. Only the
      // known A4/default section may round-trip; no headers/footers/columns.
      const expected=xml('<w:sectPr xmlns:w="'+W+'"><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>');
      requireImport(sameTree(sections[0],expected));
    }
    const para=children.filter(n=>n!==sections[0]);
    requireImport(para.length<=2049,'size-limit');
    let title='',hasTitle=false,previous='';const counts={runs:0,cells:0,images:0,imageBytes:0};
    const blocks=[],instances=[];
    const budget={left:MAX_DOC_BYTES};
    for(const p of para){
      if(is(p,W,'tbl')){
        blocks.push(readWordTable(p,styles,budget,counts));previous='table';continue;
      }
      if(is(p,W,'p')&&p.getElementsByTagNameNS(W,'drawing').length){
        blocks.push(readWordPicture(p,links,pictures,usedImages,imageIds,budget,counts));previous='image';continue;
      }
      const nodes=only(p,W,'p');
      whitelist(nodes,W,['pPr','r']);
      const prop=unique(nodes,W,'pPr');let kind='paragraph';
      if(prop){
        requireImport(nodes[0]===prop);attributes(prop);
        const pp=elements(prop);requireImport(pp.length<=1);
        if(pp.length){
          const p0=pp[0];
          if(is(p0,W,'pStyle')){
            attributes(p0,['val'],W);requireImport(!elements(p0).length);
            const s=attr(p0,'val',W);requireImport(styles&&['Normal','Title','Heading1','Heading2'].includes(s));
            kind={Normal:'paragraph',Title:'title',Heading1:'heading1',Heading2:'heading2'}[s];
          }else{
            requireImport(is(p0,W,'numPr')&&nums);attributes(p0);
            const ns=elements(p0);
            requireImport(ns.length===2&&is(ns[0],W,'ilvl')&&is(ns[1],W,'numId'));
            for(const n of ns){attributes(n,['val'],W);requireImport(!elements(n).length);}
            requireImport(attr(ns[0],'val',W)==='0');
            const id=parseNumber(attr(ns[1],'val',W),2048);
            // Actual definitions/instance ids are checked against the model
            // after all paragraphs, preserving list continuity and restart.
            const numType=numIds.get(id);
            requireImport(numType==='0'||numType==='1');
            kind=numType==='0'?'number':'bullet';
            if(previous!==kind)instances.push(kind);
            requireImport(id===instances.length);
          }
        }
      }
      const runs=readRuns(nodes,prop,budget,counts,kind==='title'?4097:4096);
      if(kind==='title'){
        requireImport(p===para[0]&&!hasTitle&&runs.length===1&&Object.keys(runs[0]).length===1);
        title=runs[0].text;hasTitle=true;counts.runs--;
        requireImport(encoder.encode(title).length<=512,'size-limit');
      }else blocks.push({kind,runs});
      previous=kind;
    }
    requireImport(usedImages.size===pictures.size,'unsupported-part');
    requireImport(counts.runs<=4096&&blocks.length>=1&&blocks.length<=2048,'size-limit');
    if(nums)requireImport(sameTree(nums,xml(numbering(instances))));
    const core=parts.get('docProps/core.xml');
    if(core){
      requireImport(is(core,CORE,'coreProperties'));
      const coreTitle=unique(elements(core),DC,'title');
      if(coreTitle)requireImport(leaf(coreTitle,false).replace(/\r\n|\r/g,'\n')===title);
    }
    const model={title,blocks};requireImport(encoder.encode(JSON.stringify(model)).length<=MAX_DOC_BYTES,'size-limit');
    return model;
  }

  function cellReference(reference) {
    const m=/^([A-Z])([1-9][0-9]{0,2})$/.exec(reference||'');
    requireImport(m&&Number(m[2])<=128,'size-limit');
    return [Number(m[2])-1,m[1].charCodeAt(0)-65];
  }
  function rectangle(reference) {
    const pair=(reference||'').split(':');requireImport(pair.length===1||pair.length===2);
    const a=cellReference(pair[0]),b=cellReference(pair.at(-1));
    requireImport(a[0]<=b[0]&&a[1]<=b[1]);return b;
  }
  function optionalMetadata(node,ns,spec) {
    if(!node)return;
    attributes(node,spec.attrs||[]);
    for(const [k,v] of Object.entries(spec.fixed||{}))requireImport(attr(node,k)===v);
    const children=elements(node);
    whitelist(children,ns,Object.keys(spec.children||{}));
    for(const [name,s] of Object.entries(spec.children||{}))optionalMetadata(unique(children,ns,name),ns,s);
  }
  function importSheetValue(cell,shared) {
    const ns=elements(cell),type=attr(cell,'t')||'n';
    requireImport(['inlineStr','s','n'].includes(type));
    if(type==='inlineStr'){
      requireImport(ns.length===1&&is(ns[0],S,'is'));attributes(ns[0]);
      const t=elements(ns[0]);requireImport(t.length===1&&is(t[0],S,'t'));return leaf(t[0]);
    }
    if(!ns.length&&type==='n')return '';
    requireImport(ns.length===1&&is(ns[0],S,'v'));
    const value=leaf(ns[0],false);requireImport(value.length<=2048,'size-limit');
    if(type==='s'){
      const index=parseNumber(value,shared.length);requireImport(index<shared.length);return shared[index];
    }
    requireImport(value===''||/^-?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(value)&&Number.isFinite(Number(value)));
    return value;
  }
  async function importXlsx(bytes) {
    const parts=await opc(bytes,SHEET_PARTS,['_rels/.rels','xl/_rels/workbook.xml.rels']);
    relationships(parts,'_rels/.rels','',[
      ['xl/workbook.xml',R+'/officeDocument'],['docProps/core.xml',PR+'/metadata/core-properties'],['docProps/app.xml',R+'/extended-properties']
    ],true);
    const links=relationships(parts,'xl/_rels/workbook.xml.rels','xl/',[
      ['xl/worksheets/sheet1.xml',R+'/worksheet'],['xl/sharedStrings.xml',R+'/sharedStrings'],
      ['xl/styles.xml',R+'/styles'],['xl/theme/theme1.xml',R+'/theme']
    ],true);
    const wb=only(parts.get('xl/workbook.xml'),S,'workbook');
    for(const [path,ns,name] of [['docProps/core.xml',CORE,'coreProperties'],['docProps/app.xml',APP,'Properties'],
      ['xl/theme/theme1.xml','http://schemas.openxmlformats.org/drawingml/2006/main','theme']]){
      if(parts.has(path))requireImport(is(parts.get(path),ns,name));
    }
    whitelist(wb,S,['sheets','workbookPr','workbookProtection','bookViews','definedNames','calcPr']);
    optionalMetadata(unique(wb,S,'workbookPr'),S,{});
    optionalMetadata(unique(wb,S,'workbookProtection'),S,{});
    optionalMetadata(unique(wb,S,'definedNames'),S,{});
    optionalMetadata(unique(wb,S,'calcPr'),S,{attrs:['calcId','fullCalcOnLoad']});
    optionalMetadata(unique(wb,S,'bookViews'),S,{children:{workbookView:{attrs:['visibility','minimized','showHorizontalScroll','showVerticalScroll','showSheetTabs','tabRatio','firstSheet','activeTab','autoFilterDateGrouping'],fixed:{visibility:'visible',firstSheet:'0',activeTab:'0'}}}});
    const sheets=only(unique(wb,S,'sheets',true),S,'sheets');
    requireImport(sheets.length===1&&is(sheets[0],S,'sheet'));
    const sheet=sheets[0];attributes(sheet,['name','sheetId','state',[R,'id']]);
    requireImport(!!attr(sheet,'name')&&[null,'visible'].includes(attr(sheet,'state'))&&!elements(sheet).length&&links.get(attr(sheet,'id',R))==='xl/worksheets/sheet1.xml');
    const st=parts.get('xl/styles.xml');
    if(st){
      // Import as values/text only. A single General-format default style may
      // be present, but custom cell formats and style-dependent values may not.
      const nodes=only(st,S,'styleSheet');
      const metadataNames=['numFmts','fonts','fills','borders','cellStyleXfs','cellXfs','cellStyles','tableStyles','colors'];
      whitelist(nodes,S,metadataNames);for(const name of metadataNames)unique(nodes,S,name);
      optionalMetadata(unique(nodes,S,'numFmts'),S,{attrs:['count'],fixed:{count:'0'}});
      const xfs=unique(nodes,S,'cellXfs',true);attributes(xfs,['count']);
      const formats=elements(xfs);
      requireImport(formats.length===1&&is(formats[0],S,'xf')&&[null,'1'].includes(attr(xfs,'count')));
      const f=formats[0];attributes(f,['numFmtId','fontId','fillId','borderId','pivotButton','quotePrefix','xfId']);
      requireImport(attr(f,'numFmtId')==='0'&&!elements(f).length&&['fontId','fillId','borderId','pivotButton','quotePrefix','xfId'].every(k=>[null,'0'].includes(attr(f,k))));
    }
    const shared=[],sst=parts.get('xl/sharedStrings.xml');
    if(sst){
      const n=only(sst,S,'sst',['count','uniqueCount']);requireImport(n.length<=128*26,'size-limit');
      const budget={left:MAX_SHEET_BYTES};
      for(const si of n){
        const ts=only(si,S,'si');requireImport(ts.length===1&&is(ts[0],S,'t'));
        shared.push(textField(leaf(ts[0]),2048,budget));
      }
      if(attr(sst,'uniqueCount')!==null)requireImport(parseNumber(attr(sst,'uniqueCount'),128*26)===shared.length);
    }
    const ws=only(parts.get('xl/worksheets/sheet1.xml'),S,'worksheet');
    whitelist(ws,S,['sheetPr','dimension','sheetViews','sheetFormatPr','sheetData','pageMargins']);
    optionalMetadata(unique(ws,S,'sheetPr'),S,{children:{outlinePr:{attrs:['summaryBelow','summaryRight']},pageSetUpPr:{}}});
    optionalMetadata(unique(ws,S,'sheetViews'),S,{children:{sheetView:{attrs:['workbookViewId'],children:{selection:{attrs:['activeCell','sqref']}}}}});
    optionalMetadata(unique(ws,S,'sheetFormatPr'),S,{attrs:['baseColWidth','defaultRowHeight']});
    optionalMetadata(unique(ws,S,'pageMargins'),S,{attrs:['left','right','top','bottom','header','footer']});
    const dim=unique(ws,S,'dimension');let bounds=null;
    if(dim){attributes(dim,['ref']);requireImport(!elements(dim).length);bounds=rectangle(attr(dim,'ref'));}
    const values=new Map(),budget={left:MAX_SHEET_BYTES};
    let lastRow=-1,maxRow=0,maxCol=0;
    const rows=only(unique(ws,S,'sheetData',true),S,'sheetData');requireImport(rows.length<=128,'size-limit');
    for(const row of rows){
      requireImport(is(row,S,'row'));attributes(row,['r']);
      const r=parseNumber(attr(row,'r'),128)-1;
      requireImport(r>=0&&r>lastRow);lastRow=r;maxRow=Math.max(maxRow,r);
      let lastCol=-1;const cells=elements(row);requireImport(cells.length<=26,'size-limit');
      for(const c of cells){
        requireImport(is(c,S,'c'));attributes(c,['r','t','s']);
        requireImport([null,'0'].includes(attr(c,'s')));
        const [cr,col]=cellReference(attr(c,'r'));
        requireImport(cr===r&&col>lastCol);lastCol=col;maxCol=Math.max(maxCol,col);
        const value=textField(importSheetValue(c,shared),2048,budget);
        requireImport(!/_x[0-9a-f]{4}_/i.test(value),'reserved-xstring-escape');
        values.set(r*26+col,value);
      }
    }
    if(bounds){requireImport(maxRow<=bounds[0]&&maxCol<=bounds[1]);[maxRow,maxCol]=bounds;}
    return Array.from({length:maxRow+1},(_,r)=>Array.from({length:maxCol+1},(_,c)=>values.get(r*26+c)??''));
  }

  window.LiteRustOfficeFormats = Object.freeze({exportDocx,exportDocxChecked,exportXlsx,importDocx,importXlsx});
})();
