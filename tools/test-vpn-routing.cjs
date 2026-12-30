// Local-only integration: Chromium -> Xray -> synthetic HTTP proxy.
// A real loopback destination deliberately accepts direct connections so a
// broken proxy/bypass policy cannot pass just because an invalid DNS name fails.
const {chromium}=require('playwright');
const net=require('node:net');
const http=require('node:http');
const fs=require('node:fs');
const {spawn}=require('node:child_process');
const assert=require('node:assert/strict');
const path=require('node:path');
const os=require('node:os');
const fixture=require('./rust-fixture.cjs');

const listen=server=>new Promise((resolve,reject)=>{
  server.once('error',reject);server.listen(0,'127.0.0.1',()=>resolve(server.address().port));
});
const close=server=>new Promise(resolve=>server.close(resolve));
const delay=ms=>new Promise(resolve=>setTimeout(resolve,ms));
async function freePort(){
  const reserved=net.createServer();
  const port=await listen(reserved);
  await close(reserved);
  // There is a small reservation-to-launch race; the child and actual
  // upstream response are both checked below, so it cannot produce a pass.
  return port;
}

async function stopCore(core){
  if(!core||core.exitCode!==null||core.signalCode!==null)return;
  let timer;
  try {
    await new Promise((resolve,reject)=>{
      core.once('exit',resolve);
      timer=setTimeout(()=>reject(new Error('Xray did not stop')),5000);
      core.kill();
    });
  } finally {clearTimeout(timer);}
}

async function waitReady(core,port,launchError){
  for(let tries=0;tries<50;tries++){
    if(launchError())throw launchError();
    if(core.exitCode!==null||core.signalCode!==null)throw new Error('Xray exited before readiness');
    const ready=await new Promise(resolve=>{
      const s=net.connect(port,'127.0.0.1');
      const finish=ok=>{s.destroy();resolve(ok);};
      s.once('connect',()=>finish(true));s.once('error',()=>finish(false));
      s.setTimeout(500,()=>finish(false));
    });
    if(ready&&core.exitCode===null&&core.signalCode===null)return;
    await delay(100);
  }
  throw new Error('Xray did not start');
}

(async()=>{
  const root=fs.realpathSync(os.tmpdir());
  const directory=fs.mkdtempSync(path.join(root,'literust-xray-fixture-'));
  const requests=[],sockets=new Set();
  let directHits=0,core,browser;
  const track=socket=>{sockets.add(socket);socket.on('error',()=>{});socket.on('close',()=>sockets.delete(socket));};
  const direct=http.createServer((_,response)=>{
    directHits++;response.end('Direct connection must never be reached by Chromium');
  });
  direct.on('connection',track);
  const upstream=net.createServer(socket=>{
    track(socket);let buffer='',tunneled=false;
    socket.on('data',chunk=>{
      buffer+=chunk.toString();
      if(buffer.length>16384){socket.destroy();return;}
      let end=buffer.indexOf('\r\n\r\n');
      if(end<0)return;
      const header=buffer.slice(0,end);buffer=buffer.slice(end+4);
      const first=header.split('\r\n')[0];
      if(first.startsWith('CONNECT ')&&!tunneled){
        requests.push(first);tunneled=true;
        socket.write('HTTP/1.1 200 Connection established\r\n\r\n');return;
      }
      requests.push(first);
      const body='<title>VPN routing test</title><h1>VPN path verified</h1>';
      socket.end(`HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: ${Buffer.byteLength(body)}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n${body}`);
    });
  });
  try {
    const upstreamPort=await listen(upstream),directPort=await listen(direct);
    const proxyPort=await freePort();
    fixture('vpn-fixtures',directory,String(proxyPort),String(upstreamPort));
    const args=JSON.parse(fs.readFileSync(path.join(directory,'browser-args.json'),'utf8'));
    // The Windows gate exercises the staged distribution, never a PATH or env substitute.
    const binary=process.platform==='win32'?path.resolve(__dirname,'../target/release/xray.exe'):process.env.LITERUST_XRAY;
    if(!binary||!path.isAbsolute(binary))throw new Error('Stage the verified Windows payload or explicitly set LITERUST_XRAY to a native absolute path on non-Windows.');
    core=spawn(binary,['run','-config','stdin:','-format','json'],{stdio:['pipe','ignore','ignore'],windowsHide:true});
    let launchError;
    core.on('error',error=>{launchError=error;});
    core.stdin.on('error',error=>{launchError=error;});
    core.stdin.end(fs.readFileSync(path.join(directory,'integration.json')));
    await waitReady(core,proxyPort,()=>launchError);

    browser=await chromium.launch({headless:true,
      executablePath:process.env.LITERUST_TEST_BROWSER_EXECUTABLE||process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH||undefined,
      args:[...args,'--disable-background-networking']});
    const page=await browser.newPage();
    await page.goto('http://vpn-check.invalid/first',{timeout:15000});
    assert.equal(await page.locator('h1').textContent(),'VPN path verified');
    assert(requests.some(r=>r.startsWith('CONNECT vpn-check.invalid:80')));

    const target=`http://127.0.0.1:${directPort}`;
    await page.goto(target+'/through-proxy',{timeout:15000});
    assert.equal(await page.locator('h1').textContent(),'VPN path verified');
    assert(requests.some(r=>r.startsWith(`CONNECT 127.0.0.1:${directPort} `)));
    assert.equal(directHits,0,'Loopback bypass must be disabled by the production browser flags');
    await stopCore(core);core=null;

    for(const url of ['http://vpn-check.invalid/after-stop',target+'/after-stop']){
      await assert.rejects(page.goto(url,{timeout:10000}),/ERR_PROXY_CONNECTION_FAILED|ERR_TUNNEL_CONNECTION_FAILED/);
    }
    assert.equal(directHits,0,'Stopped proxy must never fall back to a reachable direct endpoint');
    console.log('PASS: production proxy configuration and browser flags route HTTP and loopback through Xray; after Xray stops both requests fail with proxy errors, and the reachable direct endpoint receives zero requests. No remote provider or real key used.');
  } finally {
    try {if(browser)await browser.close();}
    finally{
      try {await stopCore(core);}
      finally{
        for(const s of sockets)s.destroy();
        await Promise.all([close(upstream),close(direct)]);
        if(path.dirname(fs.realpathSync(directory))===root)fs.rmSync(directory,{recursive:true,force:true});
      }
    }
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
