const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
(async()=>{
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  const p=await b.newPage({viewport:{width:720,height:800}}),errors=[];p.on('pageerror',e=>errors.push(e.message));
  let html=fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
  for(const name of ['editor','print','sheets','formats','host'])html=html.replace('/* OFFICE_'+name.toUpperCase()+'_SCRIPT */',fs.readFileSync('ui/office-'+name+'.js','utf8'));
  for(const name of ['editor','sheets'])html=html.replace('/* OFFICE_'+name.toUpperCase()+'_CSS */',fs.readFileSync('ui/office-'+name+'.css','utf8'));
  await p.setContent(html);
  await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};window.fixture={tabs:[{id:25,title:'Ordinary'},{id:26,title:'Office'}],active:0,live_ids:[25],url:'https://example.invalid/path?query=1',print_source:'1:0:25:7:3',hidden_tools:[],window_count:1,settings_tab:false,service_panel:null};browserUpdate(fixture);openPanel('tools');});
  await p.locator('#tool-office-fragment').click();assert.equal(await p.evaluate(()=>sent.at(-1).action),'office_capture_selection');
  const data={text:'  =SUM(A1) Кириллица\n',url:'https://example.invalid/path?query=1',unix_seconds:1760000000};
  await p.evaluate(data=>{officeEvidenceQueue(data);browserUpdate({...fixture,active:1,url:'literust://office',service_panel:'office',print_source:null})},data);
  const load=await p.evaluate(()=>sent.filter(x=>x.action==='office_load').at(-1)),revision={session:'0123456789abcdef0123456789abcdef',sequence:0};
  await p.evaluate(({load,revision})=>officeReply({request:load.request,ok:true,revision,document:{title:'Untouched',blocks:[{kind:'paragraph',runs:[]}]}}),{load,revision});
  assert.equal(await p.locator('[data-evidence-field=text]').textContent(),data.text);
  assert.equal(await p.locator('[data-evidence-field=url]').textContent(),data.url);
  await p.locator('[data-action=cancel-evidence]').click();
  assert.equal(await p.evaluate(()=>sent.filter(x=>x.action==='office_sheet_dirty'&&x.dirty).length),0);
  await p.evaluate(data=>officeEvidenceQueue(data),data);
  await p.locator('[data-action=add-evidence]').click();
  assert(await p.evaluate(()=>sent.some(x=>x.action==='office_sheet_dirty'&&x.dirty)));
  await p.locator('#office-sheet-host [data-action=save-file]').click();
  const save=await p.evaluate(()=>sent.at(-1));assert.equal(save.action,'office_sheet_save');
  const row=save.sheet.rows.at(-1);assert.deepEqual(row.slice(0,3),[data.text,data.url,new Date(data.unix_seconds*1000).toISOString()].map(value=>({kind:'text',value})));
  assert.equal(await p.locator('.office-editor__title').inputValue(),'Untouched');
  assert.deepEqual(errors,[]);
  console.log('PASS explicit capture bridge, preview/cancel, append literal selection+URL+date and native save request; original document preserved');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exit(1)});
