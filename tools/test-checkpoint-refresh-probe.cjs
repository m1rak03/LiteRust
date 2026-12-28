'use strict';
const fs=require('fs'),assert=require('assert/strict'),{chromium}=require('playwright');
const source=f=>fs.existsSync(f)?fs.readFileSync(f,'utf8'):'undefined';
(async()=>{const b=await chromium.launch({executablePath:process.env.LITERUST_CHROMIUM||undefined});try{
 const p=await b.newPage(),errors=[],requests=[];
 p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>requests.push(r.url()));
 // Existing early document-activity hook, not a simulated "clean" flag.
 await p.addInitScript({content:source('ui/page-activity.js')});await p.goto('about:blank');
 const setBody=html=>p.evaluate(s=>document.body.innerHTML=s,html);
 const check=async(expected='about:blank')=>p.evaluate(`(typeof (${source('ui/checkpoint-refresh-probe.js')})==='function') && (${source('ui/checkpoint-refresh-probe.js')})(${JSON.stringify(expected)})`);
 await setBody('<main>Read-only paper</main>');
 assert.equal(await check(),true,'read-only exact document eligible');assert.equal(await check('https://other.test'),false);
 for(const html of ['<textarea>unsubmitted</textarea>','<input type=password>','<div contenteditable>draft</div>','<iframe></iframe>','<canvas></canvas>','<custom-note></custom-note>']){
   await setBody(html);assert.equal(await check(),false,html);
 }
 await setBody('<input aria-label="edit">');await p.getByRole('textbox').fill('private');await p.locator('input').evaluate(e=>e.remove());
 assert.equal(await check(),false,'trusted editing remains protected after form removal');
 assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);console.log('PASS exact read-only document; draft, password, editable, opaque, wrong URL and prior trusted edit return only false, no network');
 }finally{await b.close()}})().catch(e=>{console.error(e);process.exitCode=1});
