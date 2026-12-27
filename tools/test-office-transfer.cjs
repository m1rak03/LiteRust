const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
(async()=>{
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  const p=await b.newPage({viewport:{width:720,height:800}}),errors=[];p.on('pageerror',e=>errors.push(e.message));
  await p.setContent('<main id="host"></main>');
  for(const name of ['editor','print','sheets','formats','host'])await p.addScriptTag({content:fs.readFileSync('ui/office-'+name+'.js','utf8')});
  await p.evaluate(()=>{window.sent=[];window.host=LiteRustOfficeHost.mount(document.querySelector('#host'),{language:'en',send:(action,data)=>sent.push({action,...data})});});
  const last=()=>p.evaluate(()=>sent.at(-1)),revision={session:'0123456789abcdef0123456789abcdef',sequence:0};
  const png=fs.readFileSync('tools/office-image-canvas.fixture.b64','utf8').trim();
  const document={title:'Заявление',blocks:[{kind:'paragraph',runs:[{text:'&'.repeat(30000)+'Проверка печати № 71'}]},{kind:'table',rows:[[{runs:[{text:'Ячейка'}]},{runs:[{text:'Значение',bold:true}]}]]},{kind:'image',png,alt:'Картинка из локальной PNG'}]};
  let load=await last();
  await p.evaluate(({load,revision,document})=>host.reply({request:load.request,ok:true,revision,document}),{load,revision,document});
  const expected=Buffer.from(await p.evaluate(async document=>Array.from(await LiteRustOfficeFormats.exportDocxChecked(document)),document));
  assert(expected.length>65536);
  await p.locator('#office-export-docx').click();
  await p.waitForFunction(()=>sent.some(x=>x.action==='office_export_begin'));
  const begin=await last();assert.equal(begin.action,'office_export_begin');assert.deepEqual(begin.expected,revision);assert.equal(begin.kind,'docx');assert.equal(begin.total_bytes,expected.length);
  const ticket={id:'fedcba9876543210fedcba9876543210',revision,kind:'docx',total_bytes:expected.length,chunks:Math.ceil(expected.length/65536)};
  await p.evaluate(({begin,revision,ticket})=>host.reply({request:begin.request,ok:true,revision,ticket}),{begin,revision,ticket});
  const bytes=[];
  for(let i=0;i<ticket.chunks;i++){
   const chunk=await last();assert.equal(chunk.action,'office_export_chunk');assert.equal(chunk.request,begin.request);assert.equal(chunk.id,ticket.id);assert.equal(chunk.index,i);assert.deepEqual(chunk.expected,revision);assert(chunk.encoded.length<=87384);
   bytes.push(Buffer.from(chunk.encoded,'base64'));
   await p.evaluate(({begin,ticket,i})=>host.chunkReply({request:begin.request,id:ticket.id,index:i,ok:true,complete:i===ticket.chunks-1}),{begin,ticket,i});
  }
  assert.deepEqual(Buffer.concat(bytes),expected);
  const finish=await last();assert.equal(finish.action,'office_export_finish');assert.equal(finish.id,ticket.id);assert.equal(finish.request,begin.request);
  await p.evaluate(({begin,revision})=>host.reply({request:begin.request,ok:true,revision,status:'export_saved'}),{begin,revision});
  assert.match(await p.locator('#office-status').innerText(),/saved/i);assert.equal((await last()).action,'office_ack');
  assert.deepEqual(errors,[]);
  console.log('PASS explicit bound multi-chunk DOCX export, exact binary identity, acknowledgement after native completion');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exit(1)});
