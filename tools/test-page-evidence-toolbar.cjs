const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
const read=p=>fs.readFileSync(p,'utf8');
let markup=read('ui/toolbar.html').replace('/* APPEARANCE_SCRIPT */',read('ui/appearance.js'))
 .replace('/* PAGE_EVIDENCE_CSS */',read('ui/page-evidence-panel.css'))
 .replace('/* PAGE_EVIDENCE_SCRIPT */',read('ui/page-evidence-panel.js'));
(async()=>{const browser=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  for(const [width,lang] of [[390,'ru'],[690,'en'],[1120,'ru']]){
   const p=await browser.newPage({viewport:{width,height:650}}),errors=[],network=[];
   p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>network.push(r.url()));
   await p.addInitScript(()=>{window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))}});
   await p.goto('about:blank');await p.setContent(markup.replace(/<html lang="ru"/,'<html lang="'+lang+'"'));
   await p.evaluate(()=>{
      browserUpdate({...state,tabs:[{id:1,title:'A'}],active:0,url:'https://example.invalid/',private_mode:false,window_count:1,current_workspace:0});
      window.evidenceFixture={private_mode:false,supported:true,scope:'1:0',context:'1:0:1:1:1:https://example.invalid/',can_capture:true,busy:false,entries:[],offer:null};
      pageEvidenceUpdate(evidenceFixture);window.openPanel('tools')
   });
   await p.locator('#tool-page-evidence').click();
   assert(await p.locator('#page-evidence').isVisible());
   assert(await p.evaluate(()=>sent.some(x=>x.action==='appearance_panel'&&x.name==='page-evidence'&&x.open)));
   await p.evaluate(()=>pageEvidenceUpdate({...evidenceFixture,context:null,can_capture:false}));
   await p.locator('[data-evidence=prepare-snapshot]').click();
   assert(await p.locator('#page-evidence').isHidden());
   assert(await p.locator('#page-evidence-quick').isDisabled());
   await p.evaluate(()=>pageEvidenceUpdate(evidenceFixture));
   // Even narrow fixture is not a native 390px window; verify the panel
   // geometry and keep quick capture keyboard reachable.
   await p.locator('#page-evidence-quick').focus();await p.keyboard.press('Enter');
   const cmd=await p.evaluate(()=>sent.filter(x=>x.action==='page_evidence').at(-1).command);
   assert.equal(cmd.operation.kind,'snapshot');
   const literal='<img src="bad"> '+'д'.repeat(500);
   await p.evaluate(({cmd,literal})=>{pageEvidenceReply({request:cmd.request,status:'preview'});pageEvidenceUpdate({...evidenceFixture,context:null,can_capture:false,offer:{token:'88',operation:{kind:'snapshot'},source:'https://example.invalid/',text:literal,saved_at:42}})},{cmd,literal});
   assert.equal(await p.locator('[data-evidence=preview-text]').textContent(),literal);assert(await p.locator('#page-evidence').isVisible());
   assert.equal(await p.locator('#page-evidence img').count(),0);
   assert(await p.locator('#page-evidence').evaluate(e=>e.scrollWidth<=e.clientWidth+1));
   await p.locator('[data-evidence=cancel-preview]').click();
   assert(await p.evaluate(()=>sent.some(x=>x.action==='page_evidence'&&x.command.kind==='cancel'&&x.command.token==='88')));
   assert.deepEqual(errors,[]);assert.deepEqual(network,[]);
   console.log('PASS actual trusted toolbar mount',width,lang);await p.close();
  }
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exit(1)});
