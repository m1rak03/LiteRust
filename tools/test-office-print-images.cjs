// Real local image print output through JS and typed Rust renderers.
// Chromium offline, Poppler parses PDF dimensions, extracts image metadata and
// rasterizes the actual PDF to prove the synthetic color blocks were printed.
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const os=require('node:os');
const {execFileSync}=require('node:child_process');
const {chromium}=require('playwright');

const root=path.resolve(__dirname,'..');
const tiny=fs.readFileSync(path.join(root,'tools/office-image-canvas.fixture.b64'),'utf8').trim();
const source={documentId:'021d0c5a1732441eb420e45f37243407',revision:12};
const formats=[
  {paper:'A4',orientation:'portrait',margins:40,width:595.276,height:841.89},
  {paper:'Letter',orientation:'landscape',margins:15,width:792,height:612}
];
const alt='Фото <b>пример</b> & "да"';

function nativeHTML(doc,{paper,orientation,margins}){
  // Existing fixture driver reads bounded JSON and does not actually print.
  return execFileSync(process.env.CARGO||'cargo',['run','--quiet','--locked','--no-default-features',
    '--example','office_print_table_fixture','--',JSON.stringify({paper,orientation,margins})],
    {cwd:root,input:JSON.stringify(doc),encoding:'utf8'});
}
const command=(cmd,args)=>execFileSync(cmd,args,{encoding:'utf8'});

function pdfInfo(file){
  const info=command('pdfinfo',[file]);
  const pages=/^Pages:\s+(\d+)/m.exec(info),dims=/^Page size:\s*([\d.]+) x ([\d.]+) pts/m.exec(info);
  assert(pages&&dims,info);return {pages:+pages[1],width:+dims[1],height:+dims[2]};
}
function colorProof(file,page=1){
  // P6 PPM holds actual RGB output pixels from the PDF, not the DOM fixture.
  const ppm=execFileSync('pdftoppm',['-r','72','-f',String(page),'-l',String(page),'-singlefile',file],{maxBuffer:16*1024*1024});
  let offset=0;
  function token(){
    while(offset<ppm.length){
      if(ppm[offset]===35){while(offset<ppm.length&&ppm[offset]!==10)offset++;}
      else if(ppm[offset]<=32)offset++;else break;
    }
    const start=offset;while(offset<ppm.length&&ppm[offset]>32)offset++;
    return ppm.toString('ascii',start,offset);
  }
  assert.equal(token(),'P6');const w=+token(),h=+token();assert.equal(token(),'255');
  assert(w>0&&h>0);assert(ppm[offset]<=32);offset++;
  // The first pixel may itself be zero or whitespace; consume only the header delimiter.
  assert.equal(ppm.length-offset,w*h*3);
  let red=0,green=0,blue=0;
  for(let i=offset;i<ppm.length;i+=3){
    const r=ppm[i],g=ppm[i+1],b=ppm[i+2];
    if(r>140&&g<90&&b<90)red++;
    if(g>120&&r<90&&b<100)green++;
    if(b>140&&r<90&&g<110)blue++;
  }
  assert(Math.min(red,green,blue)>500,'missing rendered color '+JSON.stringify({red,green,blue}));
  return {red,green,blue};
}
function crc32(buf){
  let crc=0xffffffff;
  for(const b of buf){crc^=b;for(let i=0;i<8;i++)crc=(crc>>>1)^((crc&1)?0xedb88320:0);}
  return (crc^0xffffffff)>>>0;
}
function badPngs(valid){
  const good=Buffer.from(valid,'base64');
  const fault=fn=>{const data=Buffer.from(good);fn(data);return data.toString('base64')};
  const chunk=(name,data)=>{
    const type=Buffer.from(name),l=Buffer.alloc(4),crc=Buffer.alloc(4);
    l.writeUInt32BE(data.length);crc.writeUInt32BE(crc32(Buffer.concat([type,data])));
    return Buffer.concat([l,type,data,crc]);
  };
  return [
    valid.replace(/=+$/,''), ' '+valid, 'data:image/png;base64,'+valid,'https://example.invalid/image.png',
    fault(data=>data[0]=0),fault(data=>data[data.length-1]^=1),
    fault(data=>{data.writeUInt32BE(1025,16);data.writeUInt32BE(crc32(data.subarray(12,29)),29)}),
    Buffer.concat([good,Buffer.from([0])]).toString('base64'),
    Buffer.concat([good.subarray(0,33),chunk('tEXt',Buffer.from('a\0b')),good.subarray(33)]).toString('base64')
  ];
}

(async()=>{
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),'literust-office-images-'));
  const browser=await chromium.launch({headless:true});
  try{
    const ctx=await browser.newContext({offline:true});
    const network=[],errors=[];
    ctx.on('request',r=>{if(/^(?:https?|file):/i.test(r.url()))network.push(r.url())});
    ctx.on('page',p=>p.on('pageerror',e=>errors.push(e.message)));
    const editor=await ctx.newPage(),preview=await ctx.newPage(),ordinary=await ctx.newPage();
    await ordinary.setContent('<main>ДРУГАЯ СТРАНИЦА</main>');
    await editor.setContent('<main>Editor fixture</main>');
    await editor.addScriptTag({content:fs.readFileSync(path.join(root,'ui/office-print.js'),'utf8')});
    const images=await editor.evaluate(()=>{
      function encode(w,h,noise=false){
        const c=document.createElement('canvas');c.width=w;c.height=h;
        const x=c.getContext('2d',{alpha:false});
        if(noise){
          const data=x.createImageData(w,h);let seed=12345678;
          for(let i=0;i<data.data.length;i+=4){
            for(let j=0;j<3;j++){seed=(Math.imul(seed,1664525)+1013904223)>>>0;data.data[i+j]=seed>>>24;}
            data.data[i+3]=255;
          }
          x.putImageData(data,0,0);
        }else{
          for(const [i,color] of ['#d02020','#20a020','#2040d0'].entries()){
            x.fillStyle=color;x.fillRect(i*w/3,0,w/3,h);
          }
        }
        return c.toDataURL('image/png').split(',')[1];
      }
      return {color:encode(320,180), tall:encode(120,1024),noise:encode(180,180,true),bigNoise:encode(230,230,true)};
    });
    const renderers={
      js:async(doc,{paper,orientation,margins})=>editor.evaluate(({doc,opts})=>LiteRustOfficePrint.prepare(doc,opts).html,
        {doc,opts:{...source,paper,orientation,margins}}),
      ...(!process.argv.includes('--js-only')?{rust:async(doc,layout)=>nativeHTML(doc,layout)}:{})
    };
    const document={title:'Заявление',blocks:[
      {kind:'bullet',runs:[{text:'До рисунка'}]},{kind:'image',png:images.color,alt},
      {kind:'number',runs:[{text:'После рисунка'}]}
    ]};
    for(const [name,render] of Object.entries(renderers)){
      for(const f of formats){
        await preview.setContent(await render(document,f));
        assert.equal(await preview.locator('main > ul').count(),1);
        assert.equal(await preview.locator('main > ol').count(),1);
        assert.equal(await preview.locator('main > figure > img').count(),1);
        assert.equal(await preview.locator('figure img').getAttribute('alt'),alt);
        assert.equal(await preview.locator('figure figcaption').textContent(),alt);
        assert.equal(await preview.locator('figure b,figure script,iframe,object,embed,a').count(),0);
        const natural=await preview.locator('figure img').evaluate(async img=>{
          await img.decode();return [img.naturalWidth,img.naturalHeight];
        });
        assert.deepEqual(natural,[320,180]);
        assert.equal(await preview.locator('img').getAttribute('src'),'data:image/png;base64,'+images.color);
        await ordinary.bringToFront();await preview.bringToFront();
        const filename=name+'-'+f.paper.toLowerCase()+'-image.pdf',file=path.join(dir,filename),m=f.margins+'mm';
        await preview.pdf({path:file,format:f.paper,landscape:f.orientation==='landscape',preferCSSPageSize:true,
          margin:{top:m,bottom:m,left:m,right:m},displayHeaderFooter:false});
        const props=pdfInfo(file);assert(props.pages===1&&Math.abs(props.width-f.width)<1&&Math.abs(props.height-f.height)<1,JSON.stringify(props));
        const info=command('pdfimages',['-list',file]);
        assert.match(info,/\bimage\s+320\s+180\s+(?:rgb|icc)\s+3\s+8\b/,info);
        const printed=command('pdftotext',['-enc','UTF-8','-layout',file,'-']);
        for(const s of ['Заявление','До рисунка',alt,'После рисунка'])assert(printed.includes(s),printed);
        assert(!printed.includes('ДРУГАЯ СТРАНИЦА'),printed);
        const colors=colorProof(file);
        console.log('PASS',name,f.paper,f.orientation,props.width+'×'+props.height+'pt',JSON.stringify(colors),'RGB pixels, alt literal');
        if(process.env.LITERUST_OFFICE_PRINT_QA_DIR)fs.copyFileSync(file,path.join(process.env.LITERUST_OFFICE_PRINT_QA_DIR,filename));
      }
      await preview.setViewportSize({width:280,height:500});
      await preview.setContent(await render({title:'Высокое фото',blocks:[{kind:'image',png:images.tall,alt:'Подпись'}]},formats[0]));
      const geometry=await preview.locator('figure img').evaluate(async img=>{
        await img.decode();const r=img.getBoundingClientRect();return {width:r.width,height:r.height,total:document.documentElement.scrollWidth,
          figure:img.parentElement.clientWidth,viewport:innerWidth};
      });
      assert(geometry.total<=geometry.viewport&&geometry.width<=geometry.figure+1&&geometry.height>0,JSON.stringify(geometry));
      assert(Math.abs(geometry.width/geometry.height-120/1024)<.005,JSON.stringify(geometry));
      const tallFile=path.join(dir,name+'-tall-image.pdf');
      await preview.pdf({path:tallFile,preferCSSPageSize:true,displayHeaderFooter:false});
      const tallInfo=pdfInfo(tallFile), tallImages=command('pdfimages',['-list',tallFile]);
      assert(tallInfo.pages<=2,tallInfo);
      const tallPage=/^\s*(\d+)\s+\d+\s+image\s+120\s+1024\s+(?:rgb|icc)\s+3\s+8\b/m.exec(tallImages);
      assert(tallPage,tallImages);
      console.log('PASS',name,'narrow tall image ratio preserved, printable tall image colors',JSON.stringify(colorProof(tallFile,+tallPage[1])));
      if(process.env.LITERUST_OFFICE_PRINT_QA_DIR)fs.copyFileSync(tallFile,path.join(process.env.LITERUST_OFFICE_PRINT_QA_DIR,name+'-tall-image.pdf'));
      await preview.setContent(await render({title:'Фото',blocks:[{kind:'image',png:tiny,alt:''}]},formats[0]));
      assert.equal(await preview.locator('img').getAttribute('alt'),'');
      assert.equal(await preview.locator('figcaption').count(),0);
      assert.equal(await preview.locator('img').evaluate(async img=>{await img.decode();return img.naturalWidth}),16);
    }
    const invalid=badPngs(tiny);
    const noiseBytes=Buffer.from(images.noise,'base64').length;
    assert(noiseBytes<128*1024&&noiseBytes*3>256*1024,noiseBytes);
    assert(Buffer.from(images.bigNoise,'base64').length>128*1024);
    await editor.evaluate(({tiny,invalid,noise,bigNoise,source})=>{
      const block=(png,alt='')=>({kind:'image',png,alt}), doc=(blocks)=>({title:'',blocks});
      const rejected=d=>{try{LiteRustOfficePrint.prepare(d,source)}catch{return}throw Error('Invalid image accepted')};
      for(const v of invalid)rejected(doc([block(v)]));
      rejected(doc([block(tiny,'я'.repeat(257))]));
      rejected(doc([block(tiny,'x\0')]));
      rejected(doc([block(tiny,String.fromCharCode(0xd800))]));
      rejected(doc([{...block(tiny),src:'https://example.invalid'}]));
      rejected(doc(Array(5).fill(block(tiny))));
      rejected(doc(Array(3).fill(block(noise))));
      rejected(doc([block(bigNoise)]));
      LiteRustOfficePrint.prepare(doc(Array(4).fill(block(tiny))),source);
      LiteRustOfficePrint.prepare(doc(Array(2).fill(block(noise))),source);
    },{tiny,invalid,noise:images.noise,bigNoise:images.bigNoise,source});
    assert.deepEqual(network,[]);assert.deepEqual(errors,[]);
    console.log('PASS canonical base64/PNG CRC, bounds, malformed image rejection; no external requests or page errors');
  }finally{await browser.close();fs.rmSync(dir,{recursive:true,force:true})}
})().catch(e=>{console.error(e);process.exitCode=1});
