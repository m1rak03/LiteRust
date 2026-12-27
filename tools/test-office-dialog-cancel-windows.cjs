'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const os=require('node:os');
const {once}=require('node:events');
const {spawn,execFileSync}=require('node:child_process');
const {randomBytes}=require('node:crypto');
async function phase(exe,kind,base){
 const root=fs.mkdtempSync(path.join(base,'literust-office-fixture-'));
 let child;
 try{
   const token=randomBytes(16).toString('hex');
   fs.writeFileSync(path.join(root,'fixture-token'),token,{flag:'wx'});
   child=spawn(exe,['--session-self-test',kind==='files'?'office-dialog-files':'office-dialog-print'],{
     env:{...process.env,LOCALAPPDATA:root,LITERUST_OFFICE_TEST_PARENT:base,LITERUST_OFFICE_TEST_ROOT:root,LITERUST_OFFICE_TEST_TOKEN:token},
     stdio:['ignore','ignore','pipe'],windowsHide:true,
   });
   let stderr='';child.stderr.on('data',x=>{stderr+=x;});
   const timeout=setTimeout(()=>child.kill(),kind==='files'?180000:75000);
   const [code]=await once(child,'close').finally(()=>clearTimeout(timeout));
   const items=fs.readdirSync(root);
   const report=items.includes('results.log')?fs.readFileSync(path.join(root,'results.log'),'utf8'):'No fixture result';
   const observed=items.filter(name=>name.endsWith('.observer.log')).map(name=>name+'\n'+fs.readFileSync(path.join(root,name),'utf8')).join('\n');
   // Preserve useful evidence even if system UI cannot be observed. Do not
   // report HRESULT success as actual dialog observation/cancellation.
   if(process.env.LITERUST_OFFICE_DIALOG_ARTIFACT_DIR){
     const out=fs.realpathSync(process.env.LITERUST_OFFICE_DIALOG_ARTIFACT_DIR);
     for(const name of items.filter(n=>n==='results.log'||n.endsWith('.observer.log')||n==='after-cancel.pdf')){
       fs.copyFileSync(path.join(root,name),path.join(out,kind+'-'+name),fs.constants.COPYFILE_EXCL);
     }
   }
   assert.equal(code,0,kind+' actual cancellation unverified\n'+report+'\n'+observed+'\n'+stderr);
   const expected=kind==='files'?['document-open','document-save','pdf-open','sheet-save','clean-save','docx-save','xlsx-save','pdf-save']:['system-print'];
   for(const name of expected){
      const evidence=fs.readFileSync(path.join(root,name+'.observer.log'),'utf8');
      assert.match(evidence,/OBSERVED: one new #32770 dialog/);
      assert.match(evidence,/CANCEL SENT: WM_COMMAND IDCANCEL/);
      assert.match(evidence,/CANCELLED: observed dialog destroyed/);
   }
   if(kind==='files'){
     assert.equal((report.match(/PASS: .+, exact owned picker observed\/cancelled and returned no file/g)||[]).length,8);
   }else{
     assert.match(report,/PASS: actual owned system print dialog observed and cancelled/);
     assert.match(report,/PASS: shared native PrintToPdf succeeded after dialog cancellation/);
     const python=process.env.LITERUST_PDF_TEST_PYTHON||'python';
     execFileSync(python,['-c','from pypdf import PdfReader; import sys; p=PdfReader(sys.argv[1],strict=True); assert len(p.pages)==1; assert "LiteRust native dialog cancellation fixture" in p.pages[0].extract_text()',path.join(root,'after-cancel.pdf')]);
   }
   console.log(kind+'\n'+report.trim()+'\n'+observed.trim());
 }finally{
   if(child&&child.exitCode===null)child.kill();
   const actual=fs.realpathSync(root);
   if(path.dirname(actual)===base&&path.basename(actual).startsWith('literust-office-fixture-'))await fs.promises.rm(actual,{recursive:true,force:true,maxRetries:15,retryDelay:300});
 }
}
async function run(){
 assert.equal(process.platform,'win32','Real Windows dialog test required');
 assert.ok(process.argv.length===3||process.argv.length===4,'Usage: node tools/test-office-dialog-cancel-windows.cjs path/to/literust-browser.exe [files|print|all]');
 const exe=fs.realpathSync(process.argv[2]);
 const requested=process.argv[3]||'all';assert.ok(['files','print','all'].includes(requested),'Invalid phase');
 const base=fs.realpathSync(process.env.RUNNER_TEMP||process.env.LITERUST_TEST_TEMP||os.tmpdir());
 for(const kind of requested==='all'?['files','print']:[requested])await phase(exe,kind,base);
}
run().catch(e=>{console.error(e);process.exitCode=1});
