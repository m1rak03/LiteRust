const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const js=fs.readFileSync(path.join(__dirname,'../ui/page-evidence-panel.js'),'utf8');
(async()=>{
 const b=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  for(const language of ['ru','en']){
   const p=await b.newPage({viewport:{width:390,height:650}});let errors=[];p.on('pageerror',e=>errors.push(e.message));
   await p.setContent('<button id=quick></button><main id=root></main>');
   await p.addScriptTag({content:js});
   await p.evaluate(language=>{
    window.sent=[];window.panels=[];
    window.control=LiteRustPageEvidence.mount(document.getElementById('root'),{quick:document.getElementById('quick'),language,send:(action,data)=>sent.push({action,...data}),openPanel:name=>panels.push(name)});
    window.fixture={private_mode:false,supported:true,scope:'w:1',context:'active',can_capture:true,busy:false,offer:null,entries:[]};
    control.update(fixture)
   },language);
   const latest=()=>p.evaluate(()=>sent.at(-1)?.command);
   await p.locator('#quick').click();let m=await latest();assert.equal(m.kind,'start');assert.equal(m.operation.kind,'quote');assert.equal(m.context,'active');
   await p.evaluate(request=>control.reply({request,status:'preview'}),m.request);
   assert.equal(await p.evaluate(()=>panels.at(-1)),'page-evidence');
   const secret='<img src=x onerror=alert(1)> Кириллица';
   await p.evaluate(secret=>control.update({...fixture,context:null,can_capture:false,offer:{token:'16',operation:{kind:'quote'},source:'https://example.invalid/',text:secret,saved_at:12}}),secret);
   assert.equal(await p.locator('[data-evidence=preview-text]').textContent(),secret);assert.equal(await p.locator('#root img').count(),0);
   await p.locator('[data-evidence=save-preview]').click();m=await latest();assert.equal(m.kind,'confirm');assert.equal(m.token,'16');
   await p.evaluate(request=>control.reply({request,status:'saved'}),m.request);
   await p.evaluate(secret=>control.update({...fixture,context:null,can_capture:false,entries:[{id:7,kind:'quote',literal:secret,source:'https://example.invalid/',saved_at:12,annotation:null}]}),secret);
   await p.locator('[data-evidence=prepare-compare]').click();
   assert.equal(await p.evaluate(()=>panels.at(-1)),null);
   assert.equal(await p.locator('#quick').isDisabled(),true);
   await p.evaluate(()=>control.update({...fixture,entries:[]}));await p.locator('#quick').click();m=await latest();assert.deepEqual(m.operation,{kind:'compare_selection',id:7});
   await p.evaluate(request=>control.reply({request,status:'different',comparison:{saved:'<b>literal</b>',current:'new'}}),m.request);
   assert.match(await p.locator('[data-evidence=comparison]').textContent(),/<b>literal<\/b>/);assert.equal(await p.locator('#root b').count(),0);
   await p.evaluate(()=>control.update({...fixture,scope:'w:2',context:'other',entries:[]}));
   assert.equal(await p.locator('[data-evidence=comparison]').isHidden(),true);
   await p.locator('#quick').click();assert.equal((await latest()).operation.kind,'quote');
   await p.evaluate(()=>control.update({...fixture,private_mode:true,scope:'private',context:null,can_capture:false,entries:[]}));
   assert.equal(await p.locator('#quick').isDisabled(),true);assert.equal(await p.locator('[data-evidence=preview-text]').count(),0);assert.deepEqual(errors,[]);
   console.log('PASS '+language+' explicit visible action, literal preview/confirm, compare preparation, scope isolation, private mode');await p.close();
  }
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exit(1)});
