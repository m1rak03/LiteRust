'use strict';
// Real WebView2 and packaged Xray; only two loopback HTTP backends and a direct canary.
const {spawn}=require('node:child_process'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),os=require('node:os'),net=require('node:net'),http=require('node:http');
const listen=s=>new Promise((resolve,reject)=>{s.once('error',reject);s.listen(0,'127.0.0.1',()=>resolve(s.address().port));});
(async()=>{
 const temp=fs.realpathSync(os.tmpdir()),root=fs.mkdtempSync(path.join(temp,'literust-hot-vpn-')),exe=fs.realpathSync(process.argv[2]);let child,timer,directHits=0;
 const sockets=new Set(),seen=[],servers=[];
 const backend=id=>net.createServer(s=>{
  sockets.add(s);s.on('error',()=>{});s.on('close',()=>sockets.delete(s));s.setTimeout(10000,()=>s.destroy());
  let buf='';s.on('data',chunk=>{buf+=chunk.toString();if(buf.length>16384){s.destroy();return;}
   let end;while((end=buf.indexOf('\r\n\r\n'))>=0){const first=buf.slice(0,end).split('\r\n')[0];buf=buf.slice(end+4);
    if(first.startsWith('CONNECT ')){
     if(first.split(' ')[1]==='www.gstatic.com:443'){seen.push([id,'/vpn-probe-connect']);s.end('HTTP/1.1 502 Fixture refused\r\nContent-Length: 0\r\nConnection: close\r\n\r\n');return;}
     s.write('HTTP/1.1 200 Connection established\r\n\r\n');continue;}
    let url;try{url=new URL(first.split(' ')[1],'http://127.0.0.1');}catch{s.destroy();return;}
    const p=url.pathname;seen.push([id,p]);const page=p==='/fixture-page';
    const body=page?'<input value=""><script>document.title="TEST:'+id+'"</script>':id;
    s.end('HTTP/1.1 200 OK\r\nContent-Type: '+(page?'text/html':'text/plain')+'\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: '+Buffer.byteLength(body)+'\r\n\r\n'+body);return;
   }
  });
 });
 try{
  servers.push(backend('A'),backend('B'),http.createServer((_q,r)=>{directHits++;r.end('DIRECT');}));
  const [a,b,d]=await Promise.all(servers.map(listen));
  child=spawn(exe,['--session-self-test','vpn-switch'],{windowsHide:true,stdio:'inherit',env:{...process.env,LITERUST_VPN_TEST_ROOT:root,LITERUST_VPN_TEST_A:String(a),LITERUST_VPN_TEST_B:String(b),LITERUST_VPN_TEST_DIRECT:String(d)}});
  const pid=child.pid;timer=setTimeout(()=>child.kill(),90000);const code=await new Promise((ok,no)=>{child.once('error',no);child.once('exit',ok);});assert.equal(code,0);
  const proof=fs.readFileSync(path.join(root,'result.txt'),'utf8');assert(proof.startsWith('PASS pid='+pid+':'));
  for(const [who,p] of [['A','/vpn-probe-connect'],['B','/vpn-probe-connect'],['A','/fixture-page'],['B','/fixture-after-switch'],['B','/fixture-after-failed-save']])assert(seen.some(([x,y])=>who===x&&p===y));
  assert.equal(directHits,0);console.log(proof.trim()+'; HTTPS CONNECT observed through real Xray A and B; direct hits = 0');
 }finally{clearTimeout(timer);if(child&&child.exitCode===null)child.kill();for(const s of sockets)s.destroy();
  await Promise.all(servers.filter(s=>s.listening).map(s=>new Promise(ok=>s.close(ok))));
  if(path.dirname(fs.realpathSync(root))===temp&&path.basename(root).startsWith('literust-hot-vpn-'))await fs.promises.rm(root,{recursive:true,force:true,maxRetries:10,retryDelay:250});
 }
})().catch(e=>{console.error(e);process.exitCode=1});
