'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const os=require('node:os');
const http=require('node:http');
const {once}=require('node:events');
const {spawn,execFileSync}=require('node:child_process');
const {randomBytes}=require('node:crypto');
async function run(){
 assert.equal(process.platform,'win32','Actual Windows/WebView2 required');
 assert.equal(process.argv.length,3,'Usage: node tools/test-office-pdf-reader-windows.cjs path/to/literust-browser.exe');
 const exe=fs.realpathSync(process.argv[2]);
 const python=process.env.LITERUST_PDF_TEST_PYTHON||'python';
 execFileSync(python,['-c','import pypdf']);
 const base=fs.realpathSync(process.env.RUNNER_TEMP||process.env.LITERUST_TEST_TEMP||os.tmpdir());
 const root=fs.mkdtempSync(path.join(base,'literust-pdf-reader-'));
 const token=randomBytes(16).toString('hex');
 let hits=0,child;
 const requested=http.createServer((req,res)=>{hits++;res.writeHead(200,{'Content-Type':'text/plain'}).end('Unrelated benign fixture');});
 try{
   fs.writeFileSync(path.join(root,'fixture-token'),token,{flag:'wx'});
   requested.listen(0,'127.0.0.1');await once(requested,'listening');
   child=spawn(exe,['--session-self-test','office-pdf-reader'],{
      env:{...process.env,TMP:root,TEMP:root,LOCALAPPDATA:root,LITERUST_PDF_READER_TEST_PARENT:base,LITERUST_PDF_READER_TEST_ROOT:root,
        LITERUST_PDF_READER_TEST_TOKEN:token,LITERUST_PDF_READER_TEST_PORT:String(requested.address().port)},
      stdio:['ignore','ignore','pipe'],windowsHide:true,
   });
   let stderr='';child.stderr.on('data',data=>{stderr+=data;});
   const timeout=setTimeout(()=>child.kill(),85000);
   const [code]=await once(child,'close').finally(()=>clearTimeout(timeout));
   const log=path.join(root,'results.log');const report=fs.existsSync(log)?fs.readFileSync(log,'utf8'):'No native PDF reader report';
   assert.equal(code,0,report+'\n'+stderr);
   for(const marker of ['PASS: invalid and oversized PDF files rejected','PASS: separate reader profile','PASS: real WebView2 rendered selected PDF drawing','PASS: unrelated loopback navigation denied','PASS: unrelated local PDF URI denied'])assert.ok(report.includes(marker),marker+' missing');
   assert.equal(hits,0,'Unrelated loopback endpoint received a request');
   assert.ok(fs.statSync(path.join(root,'native-reader.png')).size>1000);
   execFileSync(python,['-c','from pypdf import PdfReader; import sys; p=PdfReader(sys.argv[1],strict=True); assert len(p.pages)==1 and "LiteRust PDF reader fixture 71" in p.pages[0].extract_text()',path.join(root,'selected.pdf')]);
   console.log(report.trim());
   console.log('PASS independent selected PDF parse and zero hits on denied loopback endpoint');
   if(process.env.LITERUST_PDF_READER_TEST_ARTIFACT_DIR){
     const out=fs.realpathSync(process.env.LITERUST_PDF_READER_TEST_ARTIFACT_DIR);
     for(const name of ['results.log','native-reader.png','selected.pdf'])fs.copyFileSync(path.join(root,name),path.join(out,name),fs.constants.COPYFILE_EXCL);
   }
 }finally{
   if(child&&child.exitCode===null)child.kill();
   requested.closeAllConnections();if(requested.listening)await new Promise(resolve=>requested.close(resolve));
   const actual=fs.realpathSync(root);if(path.dirname(actual)===base&&path.basename(actual).startsWith('literust-pdf-reader-')){
      await fs.promises.rm(actual,{recursive:true,force:true,maxRetries:15,retryDelay:300});
   }
 }
}
run().catch(e=>{console.error(e);process.exitCode=1});
