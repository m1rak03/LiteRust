'use strict';
const assert=require('node:assert/strict'),http=require('node:http'),{once}=require('node:events');
const {checkProfile}=require('./link-origin-operator-fixture.cjs');
const routes=['replacement','popup','a','b'],titles=['L22 Source','L22 Popup','L22 A','L22 B'];
async function servePositive(nonce){
  assert.match(nonce,/^[a-f0-9]{32}$/);
  const hits=[]; let rejected=0;
  const server=http.createServer((req,res)=>{
    const prefix='/'+nonce+'/', route=req.url.startsWith(prefix)?req.url.slice(prefix.length):'',i=routes.indexOf(route);
    if(i<0||req.method!=='GET'||req.headers.host!=='127.0.0.1:'+server.address().port||hits.length>=32){
      rejected++;res.writeHead(404).end();return;
    }
    hits.push(route);
    res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Content-Security-Policy':"default-src 'none'; img-src data:; base-uri 'none'; form-action 'none'",'Cache-Control':'no-store','X-Content-Type-Options':'nosniff'});
    res.end('<!doctype html><meta charset=utf-8><link rel="icon" href="data:,"><title>'+titles[i]+'</title>'+(i===0?
      '<a href="popup" target="_blank">Ordinary popup</a><p><a href="a">Related A</a></p><p><a href="b">Related B</a></p>':'<h1>'+titles[i]+'</h1>'));
  });
  server.listen(0,'127.0.0.1');await once(server,'listening');
  return {base:'http://127.0.0.1:'+server.address().port+'/'+nonce+'/',hits,get rejected(){return rejected;},
    async close(){const end=once(server,'close');server.close();server.closeAllConnections();await end;}};
}
function checkExact(f){ assert.deepEqual(f.hits,routes,'missing, extra or unordered request'); assert.equal(f.rejected,0,'unexpected request'); }
module.exports={servePositive,checkExact,checkProfile};
