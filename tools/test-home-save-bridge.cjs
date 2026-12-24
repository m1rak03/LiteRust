// Exercise the actual home save bridge with synthetic, entirely local drafts.
// This Node test does not require the Rust renderer or navigate to websites.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const source = fs.readFileSync(path.join(__dirname, '../ui/home-editor.js'), 'utf8');
const bridge = source.match(/\/\/ Home save transport:[^\r\n]*[\s\S]*?\/\/ End home save transport\./)?.[0];
assert(bridge, 'The regression harness must exercise the real transport');
const makeState = tiles => ({
  widgets: ['logo','services','clock','date','title','subtitle','search','sites'].map(id => ({id,span:6,hidden:false})),
  tiles, title_text:'', subtitle_text:''
});
const small = makeState([{title:'Site',url:'https://example.test/'}]);
const big = makeState(Array.from({length:24}, (_,i) => ({
  title:'Site '+i, url:new URL('https://example.test/?id='+i+'&'.repeat(2000)).href
})));
assert(big.tiles.every(tile => tile.url.length <= 2048));
function harness(state, editing) {
  const assigned=[], statuses=[];
  const ctx={
    window:{},homeState:state,homeEditing:editing,editor:{hidden:!editing},
    document:{body:{classList:{toggle(){}}}},
    homeStatus:status=>statuses.push(status),location:{assign:url=>assigned.push(url)},
    applyHomeLayout(){},renderHomeControls(){}
  };
  vm.createContext(ctx);
  vm.runInContext(bridge,ctx);
  return {ctx,assigned,statuses,run:code=>vm.runInContext(code,ctx)};
}
for(const editing of [false,true]) {
  const h=harness(big,editing);
  assert.equal(h.run('saveHome()'),false);
  assert.equal(h.assigned.length,0);
  assert.equal(h.statuses.length,1);
  assert.match(h.statuses[0],/Слишком много данных/);
  assert.equal(h.ctx.homeEditing,true,'The blocked draft must remain visible');
  assert.equal(h.ctx.editor.hidden,false);
  assert.deepEqual(h.ctx.homeState,big);
}
{
  const h=harness(big,true);
  h.run('finishHomeEditing()');
  assert.equal(h.assigned.length,0);
  assert.equal(h.ctx.editor.hidden,false);
  assert.equal(h.ctx.homeEditing,true);
  assert.match(h.statuses.at(-1),/Слишком много данных/);
  h.ctx.homeState=small;
  h.run('finishHomeEditing()');
  assert.equal(h.assigned.length,1);
  assert.deepEqual(JSON.parse(decodeURIComponent(h.assigned[0].split('?data=')[1])),{action:'save_home',value:small});
  assert.equal(h.ctx.editor.hidden,true);
  assert.equal(h.ctx.homeEditing,false);
  assert.match(h.statuses.at(-1),/Изменения отправлены/);
}
{
  const h=harness(small,false);
  assert.equal(h.run('saveHome()'),true);
  assert.equal(h.assigned.length,1);
  assert.equal(h.ctx.editor.hidden,true,'Normal autosave does not open the editor');
}
console.log('PASS: oversized home save retains draft, warning and editor; Done waits for dispatch; normal autosave unchanged');
