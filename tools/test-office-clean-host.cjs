const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
(async()=>{
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  const p=await b.newPage({viewport:{width:720,height:800}}),errors=[];p.on('pageerror',e=>errors.push(e.message));
  await p.setContent('<main id="host"></main>');
  for(const name of ['editor','print','sheets','formats','clean-export','host'])await p.addScriptTag({content:fs.readFileSync('ui/office-'+name+'.js','utf8')});
  await p.addStyleTag({content:fs.readFileSync('ui/office-clean-export.css','utf8')});
  await p.evaluate(()=>{window.sent=[];window.host=LiteRustOfficeHost.mount(document.querySelector('#host'),{language:'en',send:(action,data)=>sent.push({action,...data})});});
  const last=()=>p.evaluate(()=>sent.at(-1)),revision={session:'0123456789abcdef0123456789abcdef',sequence:0};
  const source={title:'Synthetic sample',blocks:[{kind:'paragraph',runs:[{text:'Contact person@example.invalid, keep this sentence.'}]}]};
  let load=await last();await p.evaluate(({load,revision,source})=>host.reply({request:load.request,ok:true,revision,document:source}),{load,revision,source});
  await p.locator('#office-clean-export').click();assert.equal((await last()).action,'office_clean_preview');assert.equal((await last()).open,true);
  assert(await p.locator('.lr-clean-export').isVisible());assert(await p.locator('[data-clean-export=export]').isDisabled());
  await p.locator('[data-clean-kind~=email] input[type=checkbox]').first().check();await p.locator('[data-clean-export=apply]').click();
  const cleaned=await p.locator('[data-clean-export=text]').inputValue();assert(!cleaned.includes('person@example.invalid'));assert(cleaned.includes('keep this sentence'));
  assert((await p.locator('.office-editor__body').innerText()).includes('person@example.invalid'));
  await p.locator('[data-clean-export=review]').check();await p.locator('[data-clean-export=export]').click();
  const req=await last();assert.equal(req.action,'office_clean_export');assert.equal(req.text,cleaned);assert.deepEqual(req.expected,revision);
  await p.evaluate(({req,revision})=>host.reply({request:req.request,ok:false,revision}),{req,revision});
  await p.waitForFunction(()=>/not saved/i.test(document.querySelector('[data-clean-export=status]').textContent));
  assert.equal(await p.locator('[data-clean-export=text]').inputValue(),cleaned);
  await p.locator('[data-clean-export=export]').click();const retry=await last();assert.equal(retry.text,cleaned);
  await p.evaluate(({retry,revision})=>host.reply({request:retry.request,ok:true,revision,status:'clean_saved'}),{retry,revision});
  await p.waitForFunction(()=>/text copy saved/i.test(document.querySelector('[data-clean-export=status]').textContent));
  await p.locator('[data-clean-export=cancel]').click();assert.equal((await last()).action,'office_clean_preview');assert.equal((await last()).open,false);
  assert((await p.locator('.office-editor__body').innerText()).includes('person@example.invalid'));assert.deepEqual(errors,[]);
  console.log('PASS clean local copy explicit review, exact native text export, cancel/ack, original unchanged');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exit(1)});
