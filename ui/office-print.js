// Office v1 print preparation: create inert, self-contained markup for a dedicated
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
  function validate(doc) {
    record(doc, ['title','blocks']);
    if (!Array.isArray(doc.blocks) || !doc.blocks.length || doc.blocks.length > 2048) invalid();
    let bytes = textBytes(doc.title, 512);
    let runs = 0;
    for (const block of doc.blocks) {
      record(block, ['kind','runs']);
      if (!blockTags.has(block.kind) || !Array.isArray(block.runs) ||
          (runs += block.runs.length) > 4096) invalid();
      for (const run of block.runs) {
        record(run, ['text','bold','italic','underline']);
        for (const key of ['bold','italic','underline']) {
          if (Object.hasOwn(run,key) && typeof run[key] !== 'boolean') invalid();
        }
        bytes += textBytes(run.text, maxBytes - bytes);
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
    // Only whitelisted layout values enter CSS. No payload text enters CSS or attributes.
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
@media screen{html{background:#e5e5e5}body{margin:16px auto;padding:min(${margins}mm,${100*margins/width}%);
width:min(100%,${width}mm);min-height:${height}mm;background:#fff;box-shadow:0 2px 8px #0002}}
@media print{html,body{background:#fff}body{margin:0;padding:0}}`;
    const html = '<!doctype html><html><head><meta charset="utf-8">' +
      '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; base-uri \'none\'; form-action \'none\'">' +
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
