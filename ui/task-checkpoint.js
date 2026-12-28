// Explicit local checkpoint viewer. The native host is the authority for window,
// document identity and durable saves. No HTML strings, URL loads or storage here.
(() => {
  'use strict';
  let sequence = 0;
  const copy = {
    en: {
      title:'Task checkpoints', intro:'Save the tabs and layout of this window with a reason to come back.',
      private:'Checkpoints are unavailable here. Private windows never show or save regular checkpoints.',
      why:'Reason to return', notes:'Task notes', save:'Save checkpoint', list:'Saved checkpoints',
      empty:'No checkpoints saved.', unavailable:'Window preview unavailable. Nothing will be saved.',
      preview:'Current window', tab:'Tabs', shortened:'Shortened address: query and fragment omitted',
      known:'Position available', unknown:'Position unknown', pos:'Position', waiting:'Waiting for confirmation…',
      rejected:'Change not applied. Your draft was kept.', saved:'Checkpoint saved.', removed:'Checkpoint deleted.',
      details:'Details', restore:'Restore separately', del:'Delete', cancel:'Cancel', confirm:'Confirm restore', confirmDelete:'Confirm delete',
      restoreWarn:'Open these saved pages separately? Your current session will not be replaced. Sites may be contacted.',
      legacyReturn:'This older checkpoint has no recorded workspace. Its reason and notes stay in the checkpoint, not in a return card.',
      namedReturn:'The new window opens in the ordinary workspace; this checkpoint’s reason and notes stay in their original workspace.',
      ordinaryReturn:'Task context is shown only on eligible pages with exact saved addresses.',
      noReturn:'No saved page is eligible for task context. The reason and notes remain in the checkpoint.',
      returnInstead:'To return with context, cancel and use “Open this page with task context” on an eligible page.',
      deleteWarn:'Delete this checkpoint and its task notes? The open tabs will stay as they are.',
      submitted:'Request sent to the browser.', failed:'Could not send the request. Nothing was confirmed.',
      openHere:'Open this page with task context',observe:'Record current observation', observed:'Observed', noObs:'No observation', unknownAge:'Observation age unknown',
      ago:'ago', seconds:'s', minutes:'min', hours:'h', days:'d', savedAt:'Saved', unknownTime:'time unknown',
      split:'Split view', horizontal:'horizontal',vertical:'vertical', first:'first pane',second:'second pane',focus:'focus',
      active:'Selected', group:'Group',groups:'Groups', pinned:'pinned',collapsed:'collapsed',
      plain:'Single pane', privateText:'Enter a reason. Task notes are optional. Site forms and browsing history are not included.',
      limits:'Reason: up to 512 UTF-8 bytes. Notes: up to 16 KiB.',invalid:'Text exceeds the allowed length or contains unsupported characters.',
      notice:'Observation age is not a live check.',changed:'Window preview changed. Review it before saving.',
    },
    ru: {
      title:'Снимки задач',intro:'Сохраните вкладки и раскладку этого окна и укажите, зачем к ним вернуться.',
      private:'Здесь снимки недоступны. В приватном окне обычные снимки не показываются и не сохраняются.',
      why:'Зачем вернуться',notes:'Заметки задачи',save:'Сохранить снимок',list:'Сохранённые снимки',
      empty:'Снимков пока нет.',unavailable:'Нет предпросмотра окна. Сохранение недоступно.',
      preview:'Текущее окно',tab:'Вкладки',shortened:'Адрес сокращён: параметры и фрагмент не сохранены',
      known:'Позиция известна',unknown:'Позиция неизвестна',pos:'Позиция',waiting:'Жду подтверждения…',
      rejected:'Изменение не применено. Черновик сохранён в форме.',saved:'Снимок сохранён.',removed:'Снимок удалён.',
      details:'Подробнее',restore:'Открыть отдельно',del:'Удалить',cancel:'Отмена',confirm:'Подтвердить открытие',confirmDelete:'Подтвердить удаление',
      restoreWarn:'Открыть эти страницы отдельно? Текущий сеанс не будет заменён. Возможны обращения к сайтам.',
      legacyReturn:'У этого старого снимка не записано пространство. Причина и заметки останутся в снимке, а не в карточке возврата.',
      namedReturn:'Новое окно откроется в обычном пространстве; причина и заметки останутся в исходном пространстве.',
      ordinaryReturn:'Контекст задачи показан только на подходящих страницах с точным сохранённым адресом.',
      noReturn:'Ни одна сохранённая страница не подходит для показа контекста задачи. Причина и заметки останутся в снимке.',
      returnInstead:'Чтобы вернуться с контекстом, отмените открытие и нажмите «Открыть эту страницу с заметками задачи» у подходящей страницы.',
      deleteWarn:'Удалить снимок и его заметки? Открытые вкладки останутся на месте.',
      submitted:'Запрос передан браузеру.',failed:'Не удалось отправить запрос. Изменение не подтверждено.',
      openHere:'Открыть эту страницу с заметками задачи',observe:'Отметить текущее наблюдение',observed:'Наблюдение',noObs:'Наблюдений нет',unknownAge:'Возраст наблюдения неизвестен',
      ago:'назад',seconds:'с',minutes:'мин',hours:'ч',days:'дн.',savedAt:'Сохранено',unknownTime:'время неизвестно',
      split:'Разделённый вид',horizontal:'по горизонтали',vertical:'по вертикали',first:'первая панель',second:'вторая панель',focus:'фокус',
      active:'Выбрана',group:'Группа',groups:'Группы',pinned:'закреплена',collapsed:'свёрнута',
      plain:'Одна панель',privateText:'Укажите причину. Заметки необязательны. Данные форм и история переходов не сохраняются в снимке.',
      limits:'Причина: до 512 байт UTF-8. Заметки: до 16 КиБ.',invalid:'Текст слишком длинный или содержит недопустимые символы.',
      notice:'Возраст наблюдения не означает, что сайт перепроверен.',changed:'Предпросмотр окна изменился. Проверьте его перед сохранением.',
    },
  };
  const keyOK = v => typeof v==='string' && v.length>0 && v.length<=512 && new TextEncoder().encode(v).length<=512;
  const idOK = v => Number.isSafeInteger(v) && v > 0;
  const safeString = v => typeof v === 'string' ? v : '';
  const bytes = s => new TextEncoder().encode(s).length;
  const validText = (why,notes) => why.trim() && bytes(why)<=512 && bytes(notes)<=16384 &&
    !/[\x00-\x1f\x7f-\x9f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(why) &&
    !/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/u.test(notes);

  // A native host supplies a preview that is already sanitized. Fail closed
  // rather than rendering a raw parameterized address if the contract changes.
  const allowedInternal=new Set(['literust://newtab','literust://history','literust://bookmarks','literust://downloads']);
  function tabSafe(tab) {
    const url=tab?.url;
    if(typeof url!=='string'||typeof tab.title!=='string'||!url||url.length>8192)return false;
    if(allowedInternal.has(url))return !tab.address_shortened;
    if(!/^https?:\/\//i.test(url)||/[?#\\\x00-\x20\x7f-\x9f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(url))return false;
    try{const u=new URL(url);return !!u.hostname&&!u.username&&!u.password}catch{return false}
  }
  // Exact scoped web pages only: mirror the native return_page contract.
  // Restore separately always opens the layout in ordinary workspace 0.
  const scoped=e=>Number.isInteger(e.workspace)&&e.workspace>=0&&e.workspace<=0xffffffff;
  const returnEligible=tab=>!tab.address_shortened&&/^https?:\/\//.test(tab.url);
  const restoreContext=(e,t)=>!scoped(e)?t.legacyReturn:e.workspace!==0?
    t.namedReturn+(e.tabs.some(returnEligible)?' '+t.returnInstead:''):
    (e.tabs.some(returnEligible)?t.ordinaryReturn:t.noReturn);
  const titleFor=tab=>tab.address_shortened?new URL(tab.url).hostname:safeString(tab.title);

  function mount(root, {language='en',send}={}) {
    const loc=String(language).toLowerCase().startsWith('ru')?'ru':'en', t=copy[loc], d=root.ownerDocument;
    const frame=d.createElement('section');frame.className='lr-task-checkpoint';frame.lang=loc;root.replaceChildren(frame);
    const make=(tag,txt='',klass='')=>{const e=d.createElement(tag);if(klass)e.className=klass;if(txt!=='')e.textContent=txt;return e};
    const btn=(label,key,click)=>{const b=make('button',label);b.type='button';b.dataset.ckFocus=key;b.addEventListener('click',ev=>{if(current()&&frame.contains(b))click(ev)});return b};
    let state=null,entries=[],selected=null,confirm=null,pending=null,dead=false,why,notes,save,preview,rows,status,hint;
    let viewSignature=null,hasInput=false;
    const current = () => !dead && state?.private_mode===false && keyOK(state.context_key);
    const get = id => entries.find(e=>e.id===id);
    const say=msg=>{if(status)status.textContent=msg};
    function keyfocus(key){
      if(!key)return;
      const target=[...frame.querySelectorAll('[data-ck-focus]')].find(e=>e.dataset.ckFocus===key);
      if(target&&!target.disabled)target.focus({preventScroll:true});
    }
    const activePreview=()=>keyOK(state?.preview_key)&&Array.isArray(state?.active_tabs)&&state.active_tabs.length>0&&state.active_tabs.length<=24&&
      state.active_tabs.every(tabSafe);
    function validate(){
      if(!current()||!save)return;
      const valid=validText(why.value,notes.value);
      save.disabled=!!pending||!activePreview()||!valid;
      hint.textContent=why.value.trim()&&!valid?t.invalid:t.limits;
    }
    function time(n){
      if(!idOK(n))return t.unknownTime;
      const date=new Date(n*1000);return Number.isFinite(date.getTime())?date.toLocaleString(loc):t.unknownTime;
    }
    function age(when){
      if(!idOK(when))return t.noObs;
      if(!idOK(state.now)||state.now<when)return t.unknownAge;
      let n=state.now-when,unit=t.seconds;
      for(const [cut,word] of [[86400,t.days],[3600,t.hours],[60,t.minutes]])if(n>=cut){n=Math.floor(n/cut);unit=word;break}
      return t.observed+' '+n+' '+unit+' '+t.ago;
    }
    function intent(action,payload){
      if(!current()||payload.context_key!==state.context_key)return false;
      if(payload.mutation?.op==='save'&&payload.preview_key!==state.preview_key){say(t.changed);return false}
      try{if(typeof send!=='function'||send(action,payload)===false)throw Error();return true}
      catch{say(t.failed);return false}
    }
    function mutate(mutation){
      if(!current()||pending||sequence>=Number.MAX_SAFE_INTEGER)return;
      const request=++sequence;
      const payload={request,mutation,context_key:state.context_key};
      if(mutation.op==='save'){if(!activePreview())return;payload.preview_key=state.preview_key}
      pending={request,mutation};confirm=null;say(t.waiting);validate();renderRows();
      if(!intent('checkpoint_mutate',payload)&&pending?.request===request){
        pending=null;validate();renderRows();
      }
    }
    function build(){
      frame.replaceChildren();frame.append(make('h2',t.title),make('p',t.intro,'ck-muted'));
      if(!current()){frame.append(make('p',t.private,'ck-notice'));return}
      preview=make('details','','ck-preview');frame.append(preview);
      const form=make('form','','ck-form');
      why=make('input');why.type='text';why.autocomplete='off';why.maxLength=512;
      notes=make('textarea');notes.rows=3;notes.maxLength=16384;notes.autocomplete='off';
      const label=(s,field)=>{const el=make('label',s);el.append(field);return el};
      save=make('button',t.save,'ck-primary');save.type='submit';save.dataset.ckFocus='save';
      hint=make('small',t.limits,'ck-muted');
      form.append(make('p',t.privateText,'ck-muted'),label(t.why,why),label(t.notes,notes),hint,save);
      form.addEventListener('input',()=>{hasInput=!!(why.value||notes.value);validate()});
      form.addEventListener('submit',ev=>{ev.preventDefault();if(!current()||!frame.contains(form))return;validate();if(!save.disabled)mutate({op:'save',why:why.value,notes:notes.value})});
      status=make('p','','ck-status');status.setAttribute('role','status');
      rows=make('div','','ck-rows');frame.append(form,status,make('h3',t.list),rows);
    }
    function tabLine(tab, flags=[]){
      const li=make('li','','ck-tab');
      li.append(make('strong',titleFor(tab)),make('bdi',safeString(tab.url),'ck-address'));
      if(tab.address_shortened)li.append(make('small',t.shortened,'ck-warning'));
      if(flags.length)li.append(make('small',flags.join(' · '),'ck-muted'));
      return li;
    }
    function drawPreview(){
      const hadFocus=preview.contains(d.activeElement);
      preview.replaceChildren();
      if(!activePreview()){preview.append(make('summary',t.unavailable));preview.open=false;if(hadFocus)preview.firstChild.focus({preventScroll:true});return}
      preview.append(make('summary',t.preview+' · '+t.tab+': '+state.active_tabs.length));
      const list=make('ol');for(const tab of state.active_tabs)list.append(tabLine(tab,[tab.scroll_available&&!tab.address_shortened?t.known:t.unknown]));
      preview.append(list);if(hadFocus)preview.firstChild.focus({preventScroll:true});
    }
    function renderRows(){
      if(!current()||!rows)return;
      const focusKey=rows.contains(d.activeElement)?d.activeElement.dataset.ckFocus:null;
      rows.replaceChildren();
      if(!entries.length){rows.append(make('p',t.empty,'ck-muted'));return}
      for(const e of [...entries].reverse()){
        const id=e.id,context_key=state.context_key,card=make('article','','ck-card');card.dataset.checkpointId=String(id);
        const head=make('div','','ck-head'),name=make('div');name.append(make('h4',safeString(e.why)),make('small',t.savedAt+': '+time(e.saved_at)+' · '+t.tab+': '+e.tabs.length,'ck-muted'));
        const details=btn(t.details,'detail-'+id,()=>{confirm=null;selected=selected===id?null:id;renderRows();keyfocus('detail-'+id)});
        details.setAttribute('aria-expanded',String(selected===id));head.append(name,details);card.append(head);rows.append(card);
        if(selected!==id)continue;
        if(e.notes){const body=make('div','','ck-note');body.append(make('strong',t.notes),make('p',safeString(e.notes)));card.append(body)}
        const g=Array.isArray(e.groups)?e.groups:[];
        if(g.length){card.append(make('p',t.groups+': '+g.map(x=>[safeString(x?.title),x?.pinned?t.pinned:'',x?.collapsed?t.collapsed:''].filter(Boolean).join(' · ')).join('; '),'ck-muted'))}
        const split=e.split;
        card.append(make('p',split?t.split+' · '+(split.axis==='vertical'?t.vertical:t.horizontal)+' · '+split.percent+'% · '+t.tab+' '+split.panes.map(i=>i+1).join(' / ')+' · '+t.focus+': '+(split.focus==='second'?t.second:t.first):t.plain,'ck-muted'));
        const list=make('ol');
        e.tabs.forEach((tab,i)=>{
          const flags=[];if(i===e.active)flags.push(t.active);if(Number.isInteger(tab.group)&&g[tab.group])flags.push(t.group+': '+safeString(g[tab.group].title));
          flags.push(Array.isArray(tab.scroll_position)&&tab.scroll_position.length===2&&!tab.address_shortened?t.pos+': '+tab.scroll_position.join(', '):t.unknown);
          flags.push(age(tab.observed_at));const li=tabLine(tab,flags);
          if(returnEligible(tab)){const ob=btn(t.observe,'observe-'+id+'-'+i,()=>{
            if(current()&&get(id)===e&&!pending&&intent('checkpoint_observe',{id,tab_index:i,context_key}))say(t.submitted);
          });ob.disabled=!!pending;li.append(ob);
            if(scoped(e)){const open=btn(t.openHere,'return-'+id+'-'+i,()=>{
              if(current()&&get(id)===e&&!pending)intent('checkpoint_return_tab',{id,tab_index:i,context_key});
            });open.disabled=!!pending;li.append(open)}
          }
          list.append(li);
        });
        card.append(list,make('small',t.notice,'ck-muted'));
        const actions=make('div','','ck-actions');
        const start=(kind,label)=>{const b=btn(label,kind+'-'+id,()=>{if(!get(id)||pending)return;confirm=kind;renderRows();keyfocus('cancel-'+id)});b.disabled=!!pending;return b};
        actions.append(start('restore',t.restore),start('remove',t.del));card.append(actions);
        if(!confirm)continue;
        const kind=confirm,box=make('section','','ck-confirm'),prompt=kind==='restore'?t.restoreWarn:t.deleteWarn;
        box.setAttribute('aria-label',prompt);box.append(make('p',prompt));
        if(kind==='restore')box.append(make('p',restoreContext(e,t)));
        const controls=make('div','','ck-actions');
        controls.append(btn(t.cancel,'cancel-'+id,()=>{confirm=null;renderRows();keyfocus(kind+'-'+id)}),
          btn(kind==='restore'?t.confirm:t.confirmDelete,'confirm-'+id,()=>{
            if(!current()||pending||selected!==id||confirm!==kind||get(id)!==e)return;
            confirm=null;
            if(kind==='restore'){
              renderRows();keyfocus('restore-'+id);if(intent('checkpoint_restore',{id,context_key}))say(t.submitted);
            }else{mutate({op:'remove',id});keyfocus('detail-'+id)}
          }));
        box.addEventListener('keydown',ev=>{if(ev.key==='Escape'){ev.preventDefault();ev.stopPropagation();confirm=null;renderRows();keyfocus(kind+'-'+id)}});
        box.append(controls);card.append(box);
      }
      keyfocus(focusKey);
    }
    function reset(){
      hasInput=false;if(why)why.value='';if(notes)notes.value='';
      why=notes=save=preview=rows=status=hint=null;entries=[];selected=confirm=pending=null;viewSignature=null;
    }
    function update(next){
      if(dead)return;
      const old=state,was=current(), normal=next?.private_mode===false&&keyOK(next.context_key);
      const changed=!old||was!==normal||old.context_key!==next?.context_key;
      if(changed)reset();state=next||{};
      if(changed)build();
      if(!normal)return;
      entries=Array.isArray(state.entries)?state.entries.slice(0,32).filter(r=>idOK(r?.id)&&Array.isArray(r.tabs)&&r.tabs.length>0&&r.tabs.length<=24&&r.tabs.every(tabSafe)):[];
      if(!get(selected)){selected=null;confirm=null}
      const sig=activePreview()?JSON.stringify(state.active_tabs.map(a=>[a.url,titleFor(a),!!a.scroll_available,!!a.address_shortened])):'unavailable';
      if(!changed&&viewSignature!==sig&&why.value.trim()&&!pending)say(t.changed);
      viewSignature=sig;drawPreview();renderRows();validate();
    }
    function ack(result){
      if(!current()||!pending||result?.request!==pending.request||typeof result.ok!=='boolean')return;
      const {mutation}=pending;pending=null;
      if(result.ok&&mutation.op==='save'&&why.value===mutation.why&&notes.value===mutation.notes){why.value='';notes.value='';hasInput=false}
      say(result.ok?(mutation.op==='remove'?t.removed:t.saved):t.rejected);renderRows();validate();
    }
    build();
    return {update,ack,hasDraft:()=>hasInput||!!pending,destroy(){if(dead)return;dead=true;reset();state=null;frame.remove()}};
  }
  let rendered=null;
  function returnUpdate(s,send){
    const chip=document.getElementById('checkpoint-return-chip'),root=document.getElementById('checkpoint-return-card');
    if(!chip||!root)return;
    const c=s?.private_mode===false?s.checkpoint_return:null;
    if(!c||!keyOK(c.key)||typeof c.why!=='string'||typeof c.notes!=='string'){
      rendered=null;chip.hidden=root.hidden=true;root.replaceChildren();chip.onclick=null;chip.removeAttribute('title');return;
    }
    const ru=document.documentElement.lang.startsWith('ru');
    const signature=JSON.stringify([ru,c.key,c.why,c.notes,c.observed_at,c.refreshable]);
    if(rendered===signature)return;
    rendered=signature;
    const focused=root.contains(document.activeElement);
    const label=ru?'Зачем я вернулся':'Why I returned';
    chip.title=label;chip.setAttribute('aria-label',label);chip.hidden=root.hidden=false;
    chip.onclick=()=>{if(rendered===signature){window.openPanel('work-center');root.focus({preventScroll:true});}};
    const el=(tag,txt)=>{const node=document.createElement(tag);node.textContent=txt;return node;};
    const now=new Date(c.observed_at*1000);
    const observed=Number.isSafeInteger(c.observed_at)&&c.observed_at>0&&Number.isFinite(now.getTime())?now.toLocaleString(ru?'ru':'en'):(ru?'не зафиксировано':'not recorded');
    root.tabIndex=-1;root.setAttribute('aria-label',label);root.replaceChildren(el('h3',label),el('strong',c.why));
    if(c.notes)root.append(el('p',c.notes));
    root.append(el('p',(ru?'Последнее наблюдение: ':'Last observed: ')+observed),
      el('p',ru?'Актуальность страницы неизвестна. Фоновой проверки нет.':'Page freshness is unknown. No background check runs.'));
    const b=el('button',ru?'Обновить только эту страницу':'Reload this page only');
    b.type='button';b.disabled=c.refreshable!==true;
    b.onclick=ev=>{if(ev.isTrusted && !b.disabled && root.contains(b) && rendered===signature)send('checkpoint_refresh',{key:c.key});};
    root.append(b);if(focused)(b.disabled?root:b).focus({preventScroll:true});
  }
  window.LiteRustTaskCheckpoint=Object.freeze({mount,returnUpdate});
})();
