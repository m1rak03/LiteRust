'use strict';
// Single exact loopback document. Only its eligible literal changes between
// explicit loads/restart. No page script, no external resources or redirects.
const http=require('node:http');
const {once}=require('node:events');
const variants=['saved','changed','absent','after-stale'];
const texts={saved:'Книга 40 CHF & <b> 🧾',changed:'Книга 41 CHF & <b> 🧾',absent:'','after-stale':'Книга 42 CHF & <b> 🧾'};
function documentFor(name){
 const escape=s=>s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;');
 const text=name==='absent'?texts.saved:texts[name];
 return '<!doctype html><meta charset="utf-8"><title>Fixture snapshot</title><link rel="icon" href="data:,">'+
   '<p id="visible"'+(name==='absent'?' hidden':'')+'>'+escape(text)+'</p>'+
   '<p hidden>HIDDEN_SENTINEL</p><div style="display:none">DISPLAY_SENTINEL</div>'+
   '<form><p>FORM_SENTINEL</p><input type="password" value="PASSWORD_SENTINEL"></form>'+
   '<div contenteditable="true">EDITABLE_SENTINEL</div>';
}
function fixtureServer(nonce){
 if(!/^[a-f0-9]{32}$/.test(nonce))throw new Error('Invalid synthetic nonce');
 const hits=[],rejected=[],route='/'+nonce+'/snapshot';
 const s=http.createServer((req,res)=>{
  if(req.method!=='GET'||req.url!==route||req.headers.host!=='127.0.0.1:'+s.address().port){
   rejected.push('unexpected route, method or owner');res.writeHead(404).end();return;
  }
  const name=variants[hits.length]||'excess';hits.push(name);
  if(name==='excess'){res.writeHead(409).end();return;}
  res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store',
    'Content-Security-Policy':"default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'"});
  res.end(documentFor(name));
 });
 return (async()=>{
  s.listen(0,'127.0.0.1');await once(s,'listening');
  const port=s.address().port;
  return {url:'http://127.0.0.1:'+port+route,port,hits,rejected,async close(){const done=new Promise(resolve=>s.close(resolve));s.closeAllConnections();await done;}};
 })();
}
module.exports={fixtureServer,variants,texts};
