const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs');
(async()=>{const b=await chromium.launch({headless:true});try{const p=await b.newPage({viewport:{width:1280,height:900}}),errors=[];p.on('pageerror',e=>errors.push(e.message));await p.setContent(fs.readFileSync('ui/toolbar.html','utf8').replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8')));await p.evaluate(()=>{window.sent=[];window.ipc={postMessage:x=>sent.push(JSON.parse(x))};window.browserUpdate({tabs:[{id:1,title:'Главная'}],active:0,live_ids:[1],url:'',current_profile:'main',local_profiles:{selected:'main',profiles:[{id:'main',name:'Личный',avatar:''},{id:'00000000000000000000000000000001',name:'<img src=x onerror=evil()>',avatar:''}]}});window.openPanel('accounts');});
assert.equal(await p.locator('#profile-account').textContent(),'Л');assert.equal(await p.locator('#local-profile-list img').count(),0);
await p.locator('#local-profile-avatar').setInputFiles('docs/assets/alpha7/home.png');
await p.waitForFunction(()=>sent.some(message=>message.action==='profile_update' && message.avatar));
const upload=await p.evaluate(()=>sent.find(message=>message.action==='profile_update'));
assert.equal(upload.id,'main');
assert.equal(upload.name,'Личный');
assert.match(upload.avatar,/^data:image\/png;base64,/);
assert(upload.avatar.length<=40000);
const png=Buffer.from(upload.avatar.split(',')[1],'base64');
assert.deepEqual([png.readUInt32BE(16),png.readUInt32BE(20)],[64,64]);
const showAvatar=avatar=>p.evaluate(avatar=>{
  const profiles=state.local_profiles.profiles.map(profile=>profile.id===state.current_profile?{...profile,avatar}:profile);
  window.browserUpdate({...state,local_profiles:{...state.local_profiles,profiles}});
},avatar);
await showAvatar(upload.avatar);
assert.equal(await p.locator('#profile-account img').getAttribute('src'),upload.avatar);
await p.locator('#local-profile-avatar-reset').click();
assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:'profile_update',id:'main',name:'Личный',avatar:''});
await showAvatar('');
assert.equal(await p.locator('#profile-account').textContent(),'Л');
await p.locator('#local-profile-new-name').fill('Работа');await p.locator('#local-profile-create').click();assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:'profile_create',name:'Работа'});
await p.locator('#local-profile-name').fill('Дом');await p.locator('#local-profile-rename').click();assert.deepEqual(await p.evaluate(()=>sent.at(-1)),{action:'profile_update',id:'main',name:'Дом',avatar:''});
await p.locator('#local-profile-list').getByRole('button',{name:'<img',exact:false}).first().click();assert.equal(await p.evaluate(()=>sent.at(-1).action),'profile_switch');
p.once('dialog',d=>d.dismiss());await p.locator('#local-profile-list').getByRole('button',{name:'Удалить профиль',exact:false}).click();assert.equal(await p.evaluate(()=>sent.at(-1).action),'profile_switch');
p.once('dialog',d=>d.accept());await p.locator('#local-profile-list').getByRole('button',{name:'Удалить профиль',exact:false}).click();assert.equal(await p.evaluate(()=>sent.at(-1).action),'profile_delete');
await p.evaluate(()=>window.browserUpdate({...state,profile_details:{
  bytes:{main:1048576},
  archived:[{id:'00000000000000000000000000000002',name:'Архив',bytes:4096}]
}}));
assert.match(await p.locator('#local-profile-list').innerText(),/1 MiB/);
assert.match(await p.locator('#profile-archive-list').innerText(),/4 KiB/);
await p.locator('#profile-archive-list').getByRole('button',{name:'Восстановить'}).click();
assert.equal(await p.evaluate(()=>sent.at(-1).action),'profile_restore');
p.once('dialog',d=>d.dismiss());
await p.locator('#profile-archive-list').getByRole('button',{name:'Удалить навсегда'}).click();
assert.equal(await p.evaluate(()=>sent.at(-1).action),'profile_restore');
p.once('dialog',d=>d.accept());
await p.locator('#profile-archive-list').getByRole('button',{name:'Удалить навсегда'}).click();
assert.equal(await p.evaluate(()=>sent.at(-1).action),'profile_purge');
await p.locator('#profile-backup').click();
assert.equal(await p.evaluate(()=>sent.at(-1).action),'profile_backup');
await p.evaluate(()=>window.browserUpdate({...state,private_mode:true}));assert(await p.locator('#local-profile-create').isDisabled());assert.deepEqual(errors,[]);console.log('PASS: local profile avatar, safe labels, create/rename/switch/delete commands, confirmation and private restrictions');}finally{await b.close();}})().catch(e=>{console.error(e);process.exit(1)});
