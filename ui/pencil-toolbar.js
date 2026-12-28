// Privileged toolbar only. No page injection, persistence, stroke data, network,
// native ownership inference, or product activation until the host opts in.
(()=>{
'use strict';
const labels={
  en:{title:'Pencil drawing',show:'Show pencil controls',hide:'Hide pencil controls',begin:'Begin',undo:'Undo',done:'Done drawing',save:'Save drawing',dismiss:'Dismiss drawing',discard:'Discard unsaved drawing',cancel:'Keep drawing',
    idle:['Ready','Ready to begin a drawing.'],drawing:['Drawing','Drawing in progress.'],review:['Review','Drawing finished. Save explicitly to keep it.'],
    dirty:['Unsaved','Unsaved drawing.'],waiting:['Waiting','Waiting for browser confirmation.'],confirm:['Discard?','Discard the unsaved drawing? Choose discard or keep drawing.'],
    refused:['Not applied','Drawing change was not applied.'],saved:['Saved','Drawing saved.'],dismissed:['Closed','Drawing dismissed.']},
  ru:{title:'Рисование карандашом',show:'Показать инструменты рисования',hide:'Скрыть инструменты рисования',begin:'Начать',undo:'Отменить штрих',done:'Готово',save:'Сохранить рисунок',dismiss:'Закрыть рисунок',discard:'Удалить несохранённый рисунок',cancel:'Оставить рисунок',
    idle:['Готов','Можно начать рисовать.'],drawing:['Рисование','Идёт рисование.'],review:['Проверка','Рисунок закончен. Сохраните его явно.'],
    dirty:['Не сохранён','Рисунок не сохранён.'],waiting:['Жду','Жду подтверждения браузера.'],confirm:['Удалить?','Удалить несохранённый рисунок? Выберите удаление или оставьте черновик.'],
    refused:['Не применено','Изменение рисунка не применено.'],saved:['Сохранено','Сохранено: рисунок записан.'],dismissed:['Закрыто','Рисунок закрыт.']},
};
const uint=n=>Number.isSafeInteger(n)&&n>=0,positive=n=>uint(n)&&n>0;
function model(raw){
  if(raw?.available!==true||typeof raw.owner!=='string'||!/^[A-Za-z0-9:_-]{1,256}$/.test(raw.owner)
    ||!positive(raw.epoch)||!uint(raw.revision)||!['idle','drawing','review'].includes(raw.mode)
    ||![raw.dirty,raw.can_undo,raw.can_save].every(v=>typeof v==='boolean')
    ||(raw.mode==='idle'&&(raw.dirty||raw.can_undo||raw.can_save))||(raw.mode==='drawing'&&raw.can_save)
    ||(raw.can_save&&!raw.dirty))return null;
  const {owner,epoch,revision,mode,dirty,can_undo,can_save}=raw;
  return {owner,epoch,revision,mode,dirty,can_undo,can_save};
}
const sameOwner=(a,b)=>a?.owner===b?.owner&&a?.epoch===b?.epoch;
const sameModel=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
function scope(s){
  if(s?.private_mode!==false||s.split||!positive(s.tabs?.[s.active]?.id)||typeof s.url!=='string'||s.url.length>8192)return null;
  try{
    const u=new URL(s.url);
    if(!['http:','https:'].includes(u.protocol)||!u.hostname||u.username||u.password||/[?#\\]/.test(s.url)||u.href!==s.url)return null;
  }catch{return null}
  // This is an additional UI invalidation guard, NOT the native owner ticket.
  // Already-present toolbar state only, never emitted in a pencil command.
  return JSON.stringify([s.current_profile??null,s.current_workspace??0,s.tabs[s.active].id,s.url]);
}
function mount(root,send){
  const d=root.ownerDocument,t=d.documentElement.lang.toLowerCase().startsWith('ru')?labels.ru:labels.en;
  const get=id=>root.querySelector('#pencil-'+id),toggle=get('toggle'),strip=get('strip'),status=get('status'),announcement=get('announcement'),mark=get('dirty-mark');
  const controls=Object.fromEntries(['begin','undo','done','save','dismiss','confirm-discard','cancel-discard'].map(k=>[k,get(k)]));
  for(const [k,b] of Object.entries(controls)){
    const label=t[k==='confirm-discard'?'discard':k==='cancel-discard'?'cancel':k];
    b.title=label;b.setAttribute('aria-label',label);b.querySelector('.pencil-label').textContent=label;
  }
  root.setAttribute('aria-label',t.title);strip.setAttribute('aria-label',t.title);
  let current=null,currentScope=null,epoch=0,retired=0,sequence=0,pending=null,confirmation=null,opened=false,notice=null;
  const setText=(e,value)=>{if(e.textContent!==value)e.textContent=value};
  function textKey(){return pending?'waiting':confirmation?'confirm':notice|| (current?.dirty?'dirty':current?.mode||'idle')}
  function allowed(cmd,m=current){
    return !!m&&(cmd==='begin'?m.mode==='idle':cmd==='undo'?m.mode!=='idle'&&m.can_undo:
      cmd==='done'?m.mode==='drawing':cmd==='save'?m.mode==='review'&&m.dirty&&m.can_save:cmd==='dismiss'&&m.mode!=='idle');
  }
  function render(){
    const active=!!current,show=active&&opened,focus=d.activeElement;
    // Disabled or hidden focused controls fall back to the group's toggle. Do
    // not focus the toolbar because a routine model update arrived elsewhere.
    root.hidden=root.inert=!active;toggle.disabled=!active;
    strip.hidden=strip.inert=!show;toggle.setAttribute('aria-expanded',String(show));
    const [short,long]=active?t[textKey()]:['',''];
    setText(status,short);status.title=long;setText(announcement,long);
    mark.hidden=!current?.dirty;root.toggleAttribute('data-dirty',!!current?.dirty);
    toggle.setAttribute('aria-label',(show?t.hide:t.show)+(current?.dirty?' — '+t.dirty[1]:''));
    toggle.title=toggle.getAttribute('aria-label');
    for(const [name,b] of Object.entries(controls)){
      const confirm=name==='confirm-discard'||name==='cancel-discard';
      const visible=show&&(confirmation?confirm:!confirm&&(name==='begin'?current.mode==='idle':name==='done'?current.mode==='drawing':name==='save'?current.mode==='review':current.mode!=='idle'));
      b.hidden=!visible;b.disabled=!visible||!!pending||(!confirm&&!allowed(name));
    }
    if(active&&Object.values(controls).includes(focus)&&(focus.hidden||focus.disabled))toggle.focus({preventScroll:true});
    if(!active&&root.contains(focus))(d.querySelector('#tabs .tab.active .tab-body')||d.getElementById('address'))?.focus({preventScroll:true});
  }
  function revoke(extra=0){
    retired=Math.max(retired,epoch,extra);current=null;currentScope=null;pending=null;confirmation=null;opened=false;notice=null;render();
  }
  function update(s){
    const next=model(s?.pencil_toolbar),nextScope=scope(s);
    if(!next||!nextScope){revoke(next?.epoch||0);return;}
    if(next.epoch<=retired)return;
    if(current&&currentScope!==nextScope&&next.epoch<=epoch){revoke(next.epoch);return;}
    if(next.epoch<epoch)return;
    if(next.epoch===epoch&&current){
      if(!sameOwner(current,next)){revoke(next.epoch);return;}
      if(next.revision<current.revision)return;
      if(next.revision===current.revision){if(!sameModel(current,next))revoke(next.epoch);return;}
    }else{
      retired=Math.max(retired,epoch);pending=null;confirmation=null;opened=false;notice=null;
      epoch=next.epoch;currentScope=nextScope;
    }
    current=next;confirmation=null;notice=null;render();
  }
  function dispatch(cmd){
    if(!opened||pending||!allowed(cmd)||sequence>=Number.MAX_SAFE_INTEGER)return;
    const {owner,epoch,revision,mode}=current;
    const payload={command:cmd,request:++sequence,owner,epoch,revision};
    pending={...payload,mode};confirmation=null;notice=null;render();
    try{if(send('pencil_command',payload)===false)throw Error();}
    catch{if(pending?.request===payload.request){pending=null;notice='refused';render();}}
  }
  function ack(a){
    const p=pending;
    if(!p||!current||!sameOwner(p,current)||typeof a?.ok!=='boolean'||
      !['request','owner','epoch','revision'].every(k=>a[k]===p[k]))return;
    const supplied=a.model===undefined?null:model(a.model);
    if(a.model!==undefined&&(!supplied||!sameOwner(p,supplied)||supplied.revision<current.revision))return;
    if(supplied&&supplied.revision===current.revision&&!sameModel(supplied,current))return;
    const next=supplied||current;
    if(a.ok){
      if(next.revision<=p.revision)return;
      const applied=p.command==='begin'?next.mode==='drawing':
        p.command==='undo'?next.mode===p.mode:p.command==='done'?next.mode==='review':
        p.command==='save'?!next.dirty&&['idle','review'].includes(next.mode):next.mode==='idle'&&!next.dirty;
      if(!applied)return;
    }
    current=next;pending=null;confirmation=null;notice=a.ok?(p.command==='save'?'saved':p.command==='dismiss'?'dismissed':null):'refused';
    if(a.ok&&p.command==='dismiss')opened=false;
    render();
  }
  function first(){Object.values(controls).find(b=>!b.hidden&&!b.disabled)?.focus({preventScroll:true});}
  toggle.addEventListener('click',ev=>{
    if(!ev.isTrusted||!current)return;
    opened=!opened;confirmation=null;render();if(opened)first();
  });
  for(const [name,b] of Object.entries(controls))b.addEventListener('click',ev=>{
    if(!ev.isTrusted||b.hidden||b.disabled||!opened||!current||pending)return;
    if(name==='cancel-discard'){confirmation=null;render();controls.dismiss.focus();return;}
    if(name==='confirm-discard'){
      if(confirmation&&sameModel(confirmation,current)&&allowed('dismiss'))dispatch('dismiss');
      return;
    }
    if(name==='dismiss'&&current.dirty){confirmation=current;render();controls['cancel-discard'].focus();return;}
    dispatch(name);
  });
  root.addEventListener('keydown',ev=>{
    if(!ev.isTrusted||ev.key!=='Escape'||ev.altKey||ev.ctrlKey||ev.metaKey||!opened)return;
    ev.preventDefault();ev.stopPropagation();
    if(confirmation){confirmation=null;render();controls.dismiss.focus();}else{opened=false;render();toggle.focus();}
  });
  render();return Object.freeze({update,ack});
}
window.LiteRustPencilToolbar=Object.freeze({mount});
})();
