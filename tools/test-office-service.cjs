const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs');
(async()=>{
 const browser=await chromium.launch({headless:true,...(process.env.LITERUST_CHROMIUM?{executablePath:process.env.LITERUST_CHROMIUM}:{})});
 try{
  const page=await browser.newPage({viewport:{width:690,height:620}});
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  let html=fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8'));
  for(const name of ['editor','print','sheets','formats','host'])html=html.replace('/* OFFICE_'+name.toUpperCase()+'_SCRIPT */',fs.readFileSync('ui/office-'+name+'.js','utf8'));
  for(const name of ['editor','sheets'])html=html.replace('/* OFFICE_'+name.toUpperCase()+'_CSS */',fs.readFileSync('ui/office-'+name+'.css','utf8'));
  await page.setContent(html);
  await page.evaluate(()=>{
   window.sent=[];window.ipc={postMessage:s=>sent.push(JSON.parse(s))};
   window.fixture={tabs:[{id:25,title:'Ordinary'},{id:26,title:'Office'}],active:0,live_ids:[25],url:'https://example.invalid/',print_source:'1:0:25:7:3',hidden_tools:[],window_count:1,settings_tab:false,service_panel:null};
   window.browserUpdate(fixture);window.openPanel('tools');
  });
  assert.equal(await page.locator('#tool-office').count(),1,'Office needs an explicit service entry');
  await page.locator('#tool-office').click();
  assert.equal(await page.evaluate(()=>sent.at(-1).action),'show_office');
  await page.evaluate(()=>browserUpdate({...fixture,active:1,url:'literust://office',service_panel:'office',print_source:null}));
  assert(await page.locator('#office').isVisible());
  assert(await page.locator('#print').isHidden());
  const load=await page.evaluate(()=>sent.filter(x=>x.action==='office_load').at(-1));
  assert(load);
  const revision={session:'0123456789abcdef0123456789abcdef',sequence:0};
  await page.evaluate(({load,revision})=>officeReply({request:load.request,ok:true,revision,document:{title:'Заявление',blocks:[{kind:'paragraph',runs:[{text:'Проверка печати № 71'}]}]}}),{load,revision});
  assert.equal(await page.locator('.office-editor__title').inputValue(),'Заявление');
  assert(await page.evaluate(()=>window.officePrepareClose()));await page.evaluate(()=>window.officeUnfreeze());
  assert.equal(await page.locator('#office-read-pdf').count(),1,'separate explicit local PDF reader action');
  // Operate the real Office toolbar with the keyboard; native replies are simulated.
  await page.setViewportSize({width:320,height:680});
  await page.locator('#office-save-as').focus();
  await page.keyboard.press('Tab');
  const focused=()=>page.evaluate(()=>document.activeElement.id||document.activeElement.tagName);
  assert.equal(await focused(),'office-read-pdf');
  await page.keyboard.press('Enter');const reader=await page.evaluate(()=>sent.at(-1));assert.equal(reader.action,'office_pdf_open');
  await page.evaluate(({reader,revision})=>{officeReply({request:reader.request,ok:true,revision,status:'reader_loading'});officeReaderUpdate(true,'loading')},{reader,revision});
  assert(await page.locator('#office-host').isHidden());assert(await page.locator('#office-reader-controls').isVisible());
  assert.equal(await focused(),'office-reader-close','keyboard open must focus the visible return button');
  assert(await page.locator('#office-reader-close').isVisible());assert(await page.locator('#office-reader-controls').evaluate(e=>e.scrollWidth<=e.clientWidth+1));
  // A later native status update must not pull focus off another control.
  await page.keyboard.press('Shift+Tab');
  assert(await page.locator('#office .close-panel').evaluate(e=>e===document.activeElement));
  await page.evaluate(()=>officeReaderUpdate(true,'navigated'));
  assert(await page.locator('#office .close-panel').evaluate(e=>e===document.activeElement));
  await page.keyboard.press('Tab');
  assert.equal(await focused(),'office-reader-close');
  await page.keyboard.press('Enter');assert.equal(await page.evaluate(()=>sent.at(-1).action),'office_pdf_close');
  await page.evaluate(()=>officeReaderUpdate(false,'loading'));
  assert.equal(await focused(),'office-read-pdf','keyboard return must restore focus to the reader opener');
  // If keyboard focus left the opener before the reply, neither transition should steal it.
  await page.keyboard.press('Enter');const pendingReader=await page.evaluate(()=>sent.at(-1));assert.equal(pendingReader.action,'office_pdf_open');
  await page.locator('#office .close-panel').focus();
  await page.evaluate(({pendingReader,revision})=>{officeReply({request:pendingReader.request,ok:true,revision,status:'reader_loading'});officeReaderUpdate(true,'loading');},{pendingReader,revision});
  assert(await page.locator('#office .close-panel').evaluate(e=>e===document.activeElement));
  await page.evaluate(()=>officeReaderUpdate(false,'loading'));
  assert(await page.locator('#office .close-panel').evaluate(e=>e===document.activeElement));
  console.log('PASS: keyboard PDF entry and return at 320px; native status and late replies preserve unrelated focus');
  await page.setViewportSize({width:690,height:620});
  assert(await page.locator('#office-host').isVisible());assert.equal(await page.locator('.office-editor__title').inputValue(),'Заявление');
  await page.evaluate(()=>browserUpdate(fixture));
  assert(await page.locator('#office').isHidden());
  await page.evaluate(()=>openPanel('tools'));
  await page.locator('#tool-print').click();
  assert(await page.locator('#print').isVisible());
  assert(await page.locator('#print-pdf').isEnabled());
  assert.deepEqual(errors,[]);
  console.log('PASS: separate Office route and ordinary page print preserved');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exit(1)});
