'use strict';
const assert = require('node:assert/strict');
const http = require('node:http');
const {once} = require('node:events');

const expected = ['source', 'replacement', 'popup', 'a', 'b'];
const forbidden = ['dismissed', 'stale-child', 'editable-child', 'frame-child'];
const names = {source:'L22 Start', replacement:'L22 Source', popup:'L22 Popup', a:'L22 A', b:'L22 B'};
const entry = '<p><a id="dismiss" href="dismissed">Dismiss me</a></p><p><a id="stale" href="stale-child">Stale link</a></p><script src="change.js"></script>';
const source = '<p id="nonlink">Plain text</p><p contenteditable="true"><a id="editable" href="editable-child">Editable link</a></p><iframe title="Subframe" src="frame"></iframe><p><a id="popup" href="popup" target="_blank">Ordinary popup</a></p><p><a href="a">Related A</a></p><p><a href="b">Related B</a></p>';
// The fixture can navigate its own page. It cannot open related tabs, send
// toolbar IPC, supply provenance, inspect a native menu or create groups.
const script = "document.querySelector('#stale').addEventListener('contextmenu', e => { if(e.isTrusted) setTimeout(() => location.replace('replacement'), 1800); });";

async function serve(nonce) {
  assert.match(nonce, /^[a-f0-9]{32}$/);
  const hits = [];
  // Retain only the fact of a refusal, never an unknown URI, host or method.
  let rejected = false;
  const server = http.createServer((req, res) => {
    const prefix = '/' + nonce + '/';
    const route = req.url.startsWith(prefix) ? req.url.slice(prefix.length) : '';
    if (req.method !== 'GET' || req.headers.host !== '127.0.0.1:' + server.address().port ||
        ![...expected,...forbidden,'frame','change.js'].includes(route)) { rejected = true; res.writeHead(404).end(); return; }
    if (hits.length >= 128) { rejected = true; res.writeHead(429).end(); return; }
    hits.push(route);
    const html = '<!doctype html><meta charset=utf-8><link rel="icon" href="data:,"><title>' + (names[route] || 'L22 fixture') + '</title>';
    const body = route === 'source' ? entry : route === 'replacement' ? source :
      route === 'frame' ? '<a href="frame-child">Framed link</a>' : '<h1>' + (names[route] || 'Unexpected child') + '</h1>';
    res.writeHead(200, {'Content-Type':route === 'change.js' ? 'text/javascript; charset=utf-8':'text/html; charset=utf-8',
      'Content-Security-Policy':"default-src 'none'; script-src 'self'; frame-src 'self'; img-src data:; base-uri 'none'; form-action 'none'",
      'X-Content-Type-Options':'nosniff', 'Cache-Control':'no-store'});
    res.end(route === 'change.js' ? script : html + body);
  });
  server.listen(0,'127.0.0.1'); await once(server,'listening');
  const base = 'http://127.0.0.1:' + server.address().port + '/' + nonce + '/';
  return {base,hits, get rejected(){return rejected;}, async close(){ const end = new Promise(resolve=>server.close(resolve)); server.closeAllConnections(); await end; }};
}

function checkLoads({hits,rejected}, wanted = expected) {
  assert.equal(rejected,false,'Fixture rejected an unexpected request');
  // Reject every extra primary request, not just a missing one. The iframe
  // and external script belong to this same transient loopback origin.
  assert.deepEqual(hits.filter(x=>x!=='change.js' && x!=='frame'), wanted, 'Missing, repeated, reordered or unexpected primary document');
  assert.equal(hits.filter(x=>x==='change.js').length, 1, 'stale-document fixture script was not loaded exactly once');
  assert.equal(hits.filter(x=>x==='frame').length, 1, 'subframe was not loaded exactly once');
}

function checkProfile(snapshot, base, title) {
  assert.ok(Array.isArray(snapshot.tabs) && Array.isArray(snapshot.groups));
  const original = ['literust://newtab',...['replacement','popup','a','b'].map(x=>base+x)];
  const urls = snapshot.tabs.map(t=>t.url);
  assert.deepEqual([...urls].sort(), [...original].sort(), 'wrong live tabs');
  const group = snapshot.groups[0];
  if (title === null) {
    assert.deepEqual(urls,original,'unexpected strip order before confirmation');
    assert.equal(snapshot.groups.length, 0, 'group created without confirmation');
    assert.ok(snapshot.tabs.every(t=>t.group == null), 'group assignment before confirmation');
  } else {
    assert.equal(snapshot.groups.length, 1); assert.equal(group.title,title); assert.equal(group.color,'blue');
    assert.ok(Number.isSafeInteger(group.id) && group.id > 0);
    // Creating an ordinary group reorganizes the real strip (members move to the front).
    const assigned=snapshot.tabs.filter(t=>t.group!=null);
    assert.ok(assigned.every(t=>t.group===group.id));
    assert.deepEqual(assigned.map(t=>t.url), [base+'a',base+'b'], 'only the two related siblings in order may be grouped');
  }
}
module.exports = {serve,checkLoads,checkProfile};
