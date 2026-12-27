// Office document print preparation: create inert, self-contained markup for a dedicated
// preview. No navigation, printer, storage, IPC or active-tab access in this module.
(() => {
  'use strict';
  const prepared = new WeakSet();
  const blockTags = new Map([
    ['paragraph', 'p'], ['heading1', 'h1'], ['heading2', 'h2'], ['bullet', 'ul'], ['number', 'ol']
  ]);
  const maxBytes = 512 * 1024;
  const encoder = new TextEncoder();
  const chars = {'&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'};
  const escape = s => s.replace(/[&<>"']/g, ch => chars[ch]);
  function invalid() { throw new TypeError('Invalid Office document or print settings'); }
  function record(value, keys) {
    if (!value || typeof value !== 'object' || Array.isArray(value) ||
        Object.keys(value).some(key => !keys.includes(key))) invalid();
  }
  function identity(documentId, revision) {
    return typeof documentId === 'string' && documentId.length === 32 && /^[0-9a-f]+$/.test(documentId) &&
      Number.isSafeInteger(revision) && revision >= 0 && revision <= 0xffffffff;
  }
  function textBytes(s, remaining) {
    // JS string length is a cheap lower bound on the UTF-8 size for scalar text.
    if (typeof s !== 'string' || s.length > remaining || s.includes('\0') ||
        /[\uD800-\uDFFF]/u.test(s)) invalid();
    const bytes = encoder.encode(s).length;
    if (bytes > remaining) invalid();
    return bytes;
  }
  // The native document validator also fully decodes the PNG under an
  // allocation limit before accepting a print request. This synchronous
  // editor path independently checks the same bounded wire framing and CRC;
  // only the browser's image decoder ever interprets the pixel data.
  function imageBytes(encoded) {
    const maxImage = 128 * 1024;
    if (typeof encoded !== 'string' || encoded.length > Math.ceil(maxImage / 3) * 4) invalid();
    let binary;
    try { binary = atob(encoded); } catch { invalid(); }
    if (binary.length > maxImage || btoa(binary) !== encoded) invalid();
    const bytes = Uint8Array.from(binary, c => c.charCodeAt(0));
    const signature = [137,80,78,71,13,10,26,10];
    if (bytes.length < 8 || !signature.every((byte,i) => bytes[i] === byte)) invalid();
    const u32 = new DataView(bytes.buffer);
    function crc32(start,end) {
      let crc = 0xffffffff;
      for (let i=start;i<end;i++) {
        crc ^= bytes[i];
        for (let j=0;j<8;j++) crc = (crc >>> 1) ^ ((crc & 1) ? 0xedb88320 : 0);
      }
      return (crc ^ 0xffffffff) >>> 0;
    }
    const metadata = new Map([['sRGB',1],['gAMA',4],['cHRM',32],['pHYs',9]]);
    const seenMetadata = new Set();
    let offset=8,chunks=0,header=false,idat=false,ended=false;
    while (offset < bytes.length) {
      if (++chunks > 512 || bytes.length-offset < 12) invalid();
      const len = u32.getUint32(offset);
      if (len > bytes.length-offset-12) invalid();
      const tag = String.fromCharCode(...bytes.subarray(offset+4,offset+8));
      const start=offset+8,end=start+len;
      if (crc32(offset+4,end) !== u32.getUint32(end)) invalid();
      if (!header && tag !== 'IHDR') invalid();
      if (tag === 'IHDR' && !header && len === 13) {
        const width=u32.getUint32(start),height=u32.getUint32(start+4);
        if (width < 1 || height < 1 || width > 1024 || height > 1024 ||
            width*height > 1048576 || bytes[start+8] !== 8 ||
            ![2,6].includes(bytes[start+9]) || bytes[start+10] !== 0 ||
            bytes[start+11] !== 0 || bytes[start+12] !== 0) invalid();
        header=true;
      } else if (tag === 'IDAT' && header) {
        idat=true;
      } else if (tag === 'IEND' && idat && len === 0) {
        ended=true;
        offset+=12;
        if (offset !== bytes.length) invalid();
        break;
      } else if (metadata.has(tag) && !idat && metadata.get(tag) === len && !seenMetadata.has(tag)) {
        seenMetadata.add(tag);
      } else invalid();
      offset+=12+len;
    }
    if (!header || !ended) invalid();
    return bytes.length;
  }
  function validate(doc) {
    record(doc, ['title','blocks']);
    if (!Array.isArray(doc.blocks) || !doc.blocks.length || doc.blocks.length > 2048) invalid();
    let bytes = textBytes(doc.title, 512);
    let runs = 0;
    let cells = 0;
    let images = 0, totalImages = 0;
    function validateRuns(items) {
      if (!Array.isArray(items) || (runs += items.length) > 4096) invalid();
      for (const run of items) {
        record(run, ['text','bold','italic','underline']);
        for (const key of ['bold','italic','underline']) {
          if (Object.hasOwn(run,key) && typeof run[key] !== 'boolean') invalid();
        }
        bytes += textBytes(run.text, maxBytes - bytes);
      }
    }
    for (const block of doc.blocks) {
      if (block?.kind === 'table') {
        record(block, ['kind','rows']);
        if (!Array.isArray(block.rows) || block.rows.length < 1 || block.rows.length > 40) invalid();
        const columns = block.rows[0]?.length;
        if (!Number.isInteger(columns) || columns < 1 || columns > 8 ||
            (cells += columns * block.rows.length) > 1024) invalid();
        for (const row of block.rows) {
          if (!Array.isArray(row) || row.length !== columns) invalid();
          for (const cell of row) {
            record(cell, ['runs']);
            validateRuns(cell.runs);
          }
        }
      } else if (block?.kind === 'image') {
        record(block, ['kind','png','alt']);
        if (++images > 4 || (totalImages += imageBytes(block.png)) > 256 * 1024) invalid();
        bytes += textBytes(block.alt, Math.min(512,maxBytes-bytes));
      } else {
        record(block, ['kind','runs']);
        if (!blockTags.has(block.kind)) invalid();
        validateRuns(block.runs);
      }
    }
    if (encoder.encode(JSON.stringify(doc)).length > maxBytes) invalid();
  }
  function runHtml(run) {
    let html = escape(run.text);
    if (run.underline) html = '<u>' + html + '</u>';
    if (run.italic) html = '<em>' + html + '</em>';
    if (run.bold) html = '<strong>' + html + '</strong>';
    return html;
  }
  function bodyHtml(doc) {
    const parts = [];
    if (doc.title) parts.push('<h1 class="title" dir="auto">', escape(doc.title), '</h1>');
    let list;
    for (const block of doc.blocks) {
      const tag = blockTags.get(block.kind);
      const nextList = tag === 'ol' || tag === 'ul' ? tag : null;
      if (list && list !== nextList) parts.push('</',list,'>');
      if (nextList && nextList !== list) parts.push('<',nextList,'>');
      list = nextList;
      if (block.kind === 'table') {
        parts.push('<table><tbody>');
        for (const row of block.rows) {
          parts.push('<tr>');
          for (const cell of row) {
            parts.push('<td dir="auto">');
            for (const run of cell.runs) parts.push(runHtml(run));
            parts.push('</td>');
          }
          parts.push('</tr>');
        }
        parts.push('</tbody></table>');
        continue;
      }
      if (block.kind === 'image') {
        parts.push('<figure><img src="data:image/png;base64,',block.png,'" alt="',escape(block.alt),'">');
        if (block.alt) parts.push('<figcaption dir="auto">',escape(block.alt),'</figcaption>');
        parts.push('</figure>');
        continue;
      }
      const element = list ? 'li' : tag;
      parts.push('<',element,' dir="auto">');
      for (const run of block.runs) parts.push(runHtml(run));
      parts.push('</',element,'>');
    }
    if (list) parts.push('</',list,'>');
    return parts.join('');
  }

  function prepare(doc, options) {
    if (!options || typeof options !== 'object') invalid();
    const {documentId,revision,paper='A4',orientation='portrait',margins=15} = options;
    if (!identity(documentId,revision) || (paper !== 'A4' && paper !== 'Letter') ||
        (orientation !== 'portrait' && orientation !== 'landscape') ||
        !Number.isInteger(margins) || margins < 0 || margins > 40) invalid();
    validate(doc);
    // Only whitelisted layout values enter CSS. Image attributes use
    // canonical data-PNG bytes and escaped alternative text.
    const [w,h] = paper === 'A4' ? [210,297] : [215.9,279.4];
    const width = orientation === 'portrait' ? w : h;
    const height = orientation === 'portrait' ? h : w;
    const style = `@page{size:${paper} ${orientation};margin:${margins}mm}
*{box-sizing:border-box}html{color-scheme:light;color:#171717;background:#fff}
body{margin:0;font:11pt/1.45 system-ui,"Segoe UI",sans-serif}
h1,h2,p,li{white-space:pre-wrap;overflow-wrap:anywhere}
h1,h2{line-height:1.2;break-after:avoid}h1{font-size:17pt;margin:0 0 .45em}
h1.title{font-size:22pt;margin:0 0 .6em}h2{font-size:14pt;margin:0 0 .4em}
p,li{min-height:1.45em;margin:0 0 .4em;orphans:2;widows:2}
ol,ul{margin:0 0 .4em;padding-inline-start:1.8em}li{margin-bottom:.12em}
table{border-collapse:collapse;table-layout:fixed;width:100%;margin:0 0 .6em}
td{border:1px solid #777;vertical-align:top;padding:.2em .25em;height:1.45em;white-space:pre-wrap;overflow-wrap:anywhere}
tr{break-inside:avoid}
figure{margin:0 0 .6em;max-width:100%;break-inside:avoid}
figure img{display:block;max-width:100%;max-height:${height-2*margins-10}mm;width:auto;height:auto;object-fit:contain}
figcaption{white-space:pre-wrap;overflow-wrap:anywhere;font-size:10pt;color:#444}
@media screen{html{background:#e5e5e5}body{margin:16px auto;padding:min(${margins}mm,${100*margins/width}%);
width:min(100%,${width}mm);min-height:${height}mm;background:#fff;box-shadow:0 2px 8px #0002}td{padding:min(.2em,.5vw) min(.25em,.5vw)}}
@media print{html,body{background:#fff}body{margin:0;padding:0}}`;
    const html = '<!doctype html><html><head><meta charset="utf-8">' +
      '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; img-src data:; base-uri \'none\'; form-action \'none\'">' +
      '<meta name="referrer" content="no-referrer"><meta name="viewport" content="width=device-width,initial-scale=1">' +
      '<title>' + escape(doc.title) + '</title><style>' + style + '</style></head><body><main>' +
      bodyHtml(doc) + '</main></body></html>';
    const snapshot = Object.freeze({documentId,revision,paper,orientation,margins,html});
    prepared.add(snapshot);
    return snapshot;
  }
  function matchesSource(snapshot, current) {
    return prepared.has(snapshot) && !!current && current.documentId === snapshot.documentId &&
      current.revision === snapshot.revision;
  }
  window.LiteRustOfficePrint = Object.freeze({prepare,matchesSource});
})();
