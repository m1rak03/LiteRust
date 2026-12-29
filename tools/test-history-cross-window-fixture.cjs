// This tests only the disposable HTTP origin, never WebView2.
'use strict';
const test = require('node:test'), assert = require('node:assert/strict');
const http = require('node:http');
const {randomBytes}=require('node:crypto');
const {serve}=require('./test-history-cross-window-windows.cjs');
test('only the five nonce-scoped loopback documents count, in observed order',async()=>{
  const nonce=randomBytes(16).toString('hex'), host=await serve(nonce);
  const get=(path,method='GET')=>new Promise((resolve,reject)=>{
    const req=http.request({host:'127.0.0.1',port:host.port,path,method},res=>{
      let markup='';res.setEncoding('utf8');
      res.on('data',s=>{markup+=s;});res.on('end',()=>resolve({status:res.statusCode,markup,headers:res.headers}));res.on('error',reject);
    });req.on('error',reject);req.end();
  });
  try {
    for(const [p,m] of [['/other/a','GET'],['/'+nonce+'/x','GET'],['/'+nonce+'/a?foo','GET'],['/'+nonce+'/a','POST']]){
      assert.equal((await get(p,m)).status,404);
    }
    assert.deepEqual(host.hits,[]);
    for(const page of ['a','b','c','d','fresh']){
      const res=await get('/'+nonce+'/'+page);
      assert.equal(res.status,200);
      assert.equal(res.headers['cache-control'],'no-store');
      assert.match(res.headers['content-security-policy'],/default-src 'none'/);
      assert.ok(res.markup.includes('<main>'+page+'</main>'));
    }
    assert.deepEqual(host.hits,['a','b','c','d','fresh']);
    await get('/'+nonce+'/a');
    assert.deepEqual(host.hits,['a','b','c','d','fresh','a'],'replays cannot disappear from network evidence');
  } finally {await host.close();}
});
