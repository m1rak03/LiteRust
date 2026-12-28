// Isolated object mechanics only; CDP mouse wheel in Chromium is NOT a Windows
// native DeviceEvent or hardware-input test.
const assert=require('node:assert/strict'),fs=require('node:fs'),{chromium}=require('playwright');
(async()=>{const b=await chromium.launch({executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE,headless:true});try{
 const p=await b.newPage({viewport:{width:600,height:420}}),requests=[],errors=[];
 p.on('request',r=>requests.push(r.url()));p.on('pageerror',e=>errors.push(e.message));
 await p.setContent(fs.readFileSync('examples/heading_wheel/fixture.html','utf8'));
 const dom=await p.evaluate(()=>document.documentElement.outerHTML);
 const session=await p.context().newCDPSession(p);
 const frame=(await session.send('Page.getFrameTree')).frameTree.frame;
 const {executionContextId}=await session.send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'HeadingWheelProbe',grantUniveralAccess:false});
 const expression=fs.readFileSync('examples/heading_wheel/observer.js','utf8');
 const {result}=await session.send('Runtime.evaluate',{contextId:executionContextId,expression,returnByValue:false,objectGroup:'test',silent:true,userGesture:false});
 assert(result.objectId);
 const method=async f=>(await session.send('Runtime.callFunctionOn',{objectId:result.objectId,functionDeclaration:f,returnByValue:true,silent:true,userGesture:false})).result.value;
 const sample=()=>method('function(){return this.sample()}');
 assert.deepEqual(await sample(),{trusted:0,rejected:0,direction:0,y:0,age_ms:null});
 await p.evaluate(()=>window.dispatchEvent(new WheelEvent('wheel',{deltaY:120})));
 assert.deepEqual(await sample(),{trusted:0,rejected:1,direction:0,y:0,age_ms:null});
 await p.evaluate(()=>window.scrollTo(0,121)); await p.waitForFunction(()=>scrollY===121);
 assert.equal((await sample()).y,121);assert.equal((await sample()).trusted,0);
 await p.mouse.move(300,200);await p.mouse.wheel(0,120);
 await p.waitForFunction(()=>scrollY>121);
 const got=await sample();assert.equal(got.trusted,1);assert.equal(got.rejected,1);assert.equal(got.direction,1);assert(got.y>121&&got.age_ms>=0);
 assert.equal(await p.evaluate(()=>document.documentElement.outerHTML),dom);
 assert.equal(await method('function(){return this.dispose()}'),true);
 await p.mouse.wheel(0,120);await p.waitForFunction(y=>scrollY>y,got.y);assert.equal((await sample()).trusted,1);
 await session.send('Runtime.releaseObjectGroup',{objectGroup:'test'});
 assert.deepEqual(requests,[]);assert.deepEqual(errors,[]);
 console.log('PASS isolated Chromium observation only: synthetic wheel rejected, standalone script scroll has no trusted wheel, real Chromium wheel observed, no DOM changes, disposal stops observation');
}finally{await b.close()}})().catch(e=>{console.error(e);process.exitCode=1});
