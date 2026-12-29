'use strict';
const assert=require('node:assert/strict');
// Exactly two spellings. In particular no subpaths, query/fragment or redirects.
function layoutRoute(target,nonce){
  for(const id of ['left','right']) if(target==='/'+nonce+'/'+id)return id;
}
function layoutDocument(route){
  assert.ok(route==='left'||route==='right');
  return '<title>Layout '+route+'</title><main id="layout-'+route+'" style="height:9000px">'+route+'</main>';
}
// Creation order of two WebViews does not establish the transport arrival order.
// Never sort the entire run: both source documents must precede the restored pair.
function verifyLayoutHits(hits){
  assert.equal(hits.length,4,'Exactly two loads in each of two owned windows');
  for(const i of [0,2]) assert.deepEqual(hits.slice(i,i+2).sort(),['left','right']);
}
module.exports={layoutRoute,layoutDocument,verifyLayoutHits};
