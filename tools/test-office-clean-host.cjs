const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
(async()=>{
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  const p=await b.newPage({viewport:{width:720,height:800}}),errors=[];p.on('pageerror',e=>errors.push(e.message));
  let html=fs.readFileSync('ui/toolbar.html','utf8').replace('<html lang="ru">','<html lang="en">').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
  for(const name of ['editor','print','sheets','formats','clean','host']){
   const stem='ui/office-'+(name==='clean'?'clean-export':name);
   html=html.replace('/* OFFICE_'+name.toUpperCase()+'_SCRIPT */',fs.readFileSync(stem+'.js','utf8'));
   if(['editor','sheets','clean'].includes(name))html=html.replace('/* OFFICE_'+name.toUpperCase()+'_CSS */',fs.readFileSync(stem+'.css','utf8'));
  }
  await p.setContent(html);
  await p.evaluate(()=>{
   window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
   browserUpdate({tabs:[{id:26,title:'Office'}],active:0,live_ids:[],url:'literust://office',service_panel:'office',print_source:null,hidden_tools:[],window_count:1,settings_tab:false});
  });
  const last=()=>p.evaluate(()=>sent.at(-1)),revision={session:'0123456789abcdef0123456789abcdef',sequence:0};
  const source={title:'Synthetic sample',blocks:[{kind:'paragraph',runs:[{text:'Contact person@example.invalid, keep this sentence.'}]}]};
  const load=await p.evaluate(()=>sent.find(x=>x.action==='office_load'));await p.evaluate(({load,revision,source})=>officeReply({request:load.request,ok:true,revision,document:source}),{load,revision,source});
  // The preview is added below the trigger, often below the fold in a short window.
  // Verify actual keyboard activation and focus visibility in the service's scrollport.
  const openClean=p.locator('#office-clean-export'),clean=p.locator('#office-clean-host');
  for(const [width,height,zoom] of [[690,400,1],[690,500,1.5],[690,400,2]]){
   await p.setViewportSize({width,height});
   await p.evaluate(z=>document.documentElement.style.zoom=z,zoom);
   await openClean.press('Enter');
   const focusState=()=>p.evaluate(()=>{
    const active=document.activeElement,r=active.getBoundingClientRect(),pane=document.querySelector('#office').getBoundingClientRect();
    return {target:active.id||active.tagName,visible:r.width>0&&r.height>0&&r.top>=pane.top&&r.bottom<=pane.bottom};
   });
   const opened=await focusState();
   await p.keyboard.press('Tab');
   const next=await p.evaluate(()=>document.activeElement.dataset.cleanExport);
   const cancel=clean.locator('[data-clean-export=cancel]');
   for(let i=0;i<24&&!await cancel.evaluate(e=>e===document.activeElement);i++)await p.keyboard.press('Tab');
   assert(await cancel.evaluate(e=>e===document.activeElement),'Cancel reachable with Tab');
   await p.keyboard.press('Enter');
   const closed=await focusState();
   assert.deepEqual({opened,next,closed},{opened:{target:'H2',visible:true},next:'refresh',closed:{target:'office-clean-export',visible:true}},
    'Clean export keyboard round-trip at '+width+'x'+height+' zoom '+zoom+': '+JSON.stringify({opened,next,closed}));
   assert(await clean.isHidden());
   console.log('PASS clean export keyboard focus entry, next action, cancel and return',width+'x'+height,zoom*100+'%');
  }
  await p.evaluate(()=>document.documentElement.style.zoom='');
  await p.setViewportSize({width:720,height:800});
  await p.locator('#office-clean-export').click();assert.equal((await last()).action,'office_clean_preview');assert.equal((await last()).open,true);
  assert(await p.locator('.lr-clean-export').isVisible());assert(await p.locator('[data-clean-export=export]').isDisabled());
  const emailHint=clean.locator('[data-clean-kind~=email] input').first(), review=clean.locator('[data-clean-export=review]'),
   save=clean.locator('[data-clean-export=export]'),status=clean.locator('[data-clean-export=status]'),text=clean.locator('textarea');
  const initial='Synthetic sample\n\nContact person@example.invalid, keep this sentence.';
  assert.equal(await text.inputValue(),initial);
  await review.check();assert(await save.isEnabled());
  // Marking a suggestion requests a change, but does not yet alter the visible copy.
  await emailHint.check();
  assert.equal(await review.isChecked(),false,'A newly marked suggestion must clear the previous review');
  assert(await review.isDisabled());assert(await save.isDisabled());assert.equal(await text.inputValue(),initial);
  assert.match(await status.innerText(),/redact checked/i);
  await emailHint.uncheck();assert(await review.isEnabled());assert(!(await review.isChecked()));assert(await save.isDisabled());
  await emailHint.check();await clean.locator('[data-clean-export=apply]').click();
  const cleaned=await text.inputValue();assert.equal(cleaned,'Synthetic sample\n\nContact [REDACTED], keep this sentence.');
  assert(await review.isEnabled());assert(!(await review.isChecked()));assert(await save.isDisabled());
  assert.equal(await p.evaluate(()=>sent.filter(req=>req.action==='office_clean_export').length),0);
  assert((await p.locator('.office-editor__body').innerText()).includes('person@example.invalid'));
  await p.locator('[data-clean-export=review]').check();await p.locator('[data-clean-export=export]').click();
  const req=await last();assert.equal(req.action,'office_clean_export');assert.equal(req.text,cleaned);assert.deepEqual(req.expected,revision);
  await p.evaluate(({req,revision})=>officeReply({request:req.request,ok:false,revision}),{req,revision});
  await p.waitForFunction(()=>/not saved/i.test(document.querySelector('[data-clean-export=status]').textContent));
  assert.equal(await p.locator('[data-clean-export=text]').inputValue(),cleaned);
  await p.locator('[data-clean-export=export]').click();const retry=await last();assert.equal(retry.text,cleaned);
  await p.evaluate(({retry,revision})=>officeReply({request:retry.request,ok:true,revision,status:'clean_saved'}),{retry,revision});
  await p.waitForFunction(()=>/text copy saved/i.test(document.querySelector('[data-clean-export=status]').textContent));
  await p.locator('[data-clean-export=cancel]').click();assert.equal((await last()).action,'office_clean_preview');assert.equal((await last()).open,false);
  assert((await p.locator('.office-editor__body').innerText()).includes('person@example.invalid'));assert.deepEqual(errors,[]);
  console.log('PASS clean local copy explicit review, exact native text export, cancel/ack, original unchanged');
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exit(1)});
