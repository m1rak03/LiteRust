'use strict';
(() => {
  // All external navigation is delegated by opaque item identity on a user click.
  // Data displayed here is literal text; no markup, URL attributes, fetch or timers.
  const copies = {
    en: {
      activate:'Make active goal',pauseGoal:'Pause goal',linkGoal:'Link this tab',relinkGoal:'Move this tab to this goal',unlinkGoal:'Unlink this tab',goalHere:'Active in this workspace',linkedTabs:'Linked tabs in this window',none:'None',annotated:'Pages with saved annotations',annotation:'Local evidence record',
      heading:'Work items', lead:'Local goals, reminders and reading. Nothing opens automatically.',
      private:'Work items are unavailable in private windows.', unfinished:'Unfinished', task:'Tasks',
      deferred:'Deferred', decision:'Decisions', reading:'Reading queue', search:'Search work items',
      newTask:'New task', newDeferred:'New deferred item', newDecision:'New decision', newReading:'New reading item',
      available:'Available minutes', readingHint:'Saved order. Skip an article if it exceeds the remaining minutes.', planned:'Planned', invalidBudget:'Enter a whole number from 0 to 65535.',
      unknown:'Unknown duration', known:'Estimated duration', mins:'min', due:'Due', scheduled:'Deferred until',
      contextOnly:'No time specified', complete:'Complete', reopen:'Reopen', completed:'Completed',
      open:'Open page', source:'Open source', edit:'Edit', delete:'Delete', confirm:'Confirm deletion', cancel:'Cancel',
      empty:'No matching items.', title:'Title', url:'URL', context:'Context', time:'Due date and local time (optional)',
      timeHint:'Enter a date or context. A saved time can show a local toolbar badge. The page will not open by itself.',
      current:'Use current page', shortened:'Use shortened address',
      shortenedHint:'The query (?) and fragment (#) are left out for privacy. This link may open a different page. Use the address shown below, or enter the link you want in the URL field.',
      reviewLink:'I checked the full URL above for private information and want to save it, including its query or fragment.',
      step:'Step', checked:'completed', addStep:'Add checklist step',
      removeStep:'Remove checklist step', addRow:'Add comparison row', removeRow:'Remove comparison row',
      option:'Option', criterion:'Criterion', value:'Value', sourceUrl:'Source URL',
      minutes:'Estimated minutes (optional)', minutesHint:'Leave blank when the reading time is unknown.',
      save:'Save', pending:'Saving…', saved:'Saved.', refused:'The change was not saved. Review the values or refresh the item and try again.',
      choose:'Choose a valid date or enter a nonempty context.', invalidUrl:'Enter an HTTP or HTTPS URL without credentials.',
      invalidFields:'Check the required fields and limits.', maximum:'Maximum reached.', unknownGroup:'Reading time unknown', outsideGroup:'Outside available time', unplannedGroup:'Not planned',
      completedGroup:'Completed reading', compare:'Comparison', editing:'Edit item', creating:'New item',
      removeQuestion:'Delete this item?', checklist:'Checklist', noSteps:'No checklist steps.'
    },
    ru: {
      activate:'Сделать активной целью',pauseGoal:'Приостановить цель',linkGoal:'Связать эту вкладку',relinkGoal:'Перенести эту вкладку к цели',unlinkGoal:'Отвязать эту вкладку',goalHere:'Активная цель пространства',linkedTabs:'Связанные вкладки в этом окне',none:'Нет',annotated:'Страницы с сохранёнными заметками',annotation:'Локальная запись',
      heading:'Рабочие задачи', lead:'Локальные цели, отложенные страницы и чтение. Ничего не открывается автоматически.',
      private:'Рабочие задачи недоступны в приватном окне.', unfinished:'Незавершённые', task:'Задачи',
      deferred:'Отложенные', decision:'Решения', reading:'Очередь чтения', search:'Поиск по задачам',
      newTask:'Новая задача', newDeferred:'Отложить страницу', newDecision:'Новое решение', newReading:'Добавить в очередь чтения',
      available:'Свободные минуты', readingHint:'В порядке сохранения. Если времени не хватает, пробуем следующую статью.', planned:'Запланировано', invalidBudget:'Введите целое число от 0 до 65535.',
      unknown:'Время неизвестно', known:'Оценка времени', mins:'мин', due:'Срок наступил', scheduled:'Отложено до',
      contextOnly:'Время не задано', complete:'Завершить', reopen:'Возобновить', completed:'Завершено',
      open:'Открыть страницу', source:'Открыть источник', edit:'Редактировать', delete:'Удалить', confirm:'Подтвердить удаление', cancel:'Отмена',
      empty:'Ничего не найдено.', title:'Заголовок', url:'URL', context:'Контекст', time:'Дата и местное время (необязательно)',
      timeHint:'Укажите дату или контекст. В назначенное время браузер может показать отметку на панели. Страница сама не откроется.',
      current:'Текущая страница', shortened:'Использовать сокращённый адрес',
      shortenedHint:'Параметры (?) и фрагмент (#) не скопированы для конфиденциальности. Ссылка может открыть другую страницу. Используйте адрес ниже или введите нужную ссылку в поле URL.',
      reviewLink:'Я проверил полный адрес выше и хочу сохранить его вместе с параметрами или фрагментом. Личных данных, которые я не хочу сохранять, в нём нет.',
      step:'Шаг', checked:'выполнен', addStep:'Добавить шаг',
      removeStep:'Удалить шаг', addRow:'Добавить строку сравнения', removeRow:'Удалить строку сравнения',
      option:'Вариант', criterion:'Критерий', value:'Значение', sourceUrl:'URL источника',
      minutes:'Оценка в минутах (необязательно)', minutesHint:'Оставьте пустым, если время чтения неизвестно.',
      save:'Сохранить', pending:'Сохранение…', saved:'Сохранено.', refused:'Изменение не сохранено. Проверьте поля или обновите карточку и повторите попытку.',
      choose:'Укажите допустимую дату или контекст.', invalidUrl:'Укажите HTTP(S)-адрес без учётных данных.',
      invalidFields:'Проверьте обязательные поля и ограничения.', maximum:'Достигнут предел.', unknownGroup:'Неизвестное время чтения', outsideGroup:'Не помещаются', unplannedGroup:'Не запланированы',
      completedGroup:'Завершённое чтение', compare:'Сравнение', editing:'Редактирование', creating:'Новая запись',
      removeQuestion:'Удалить эту запись?', checklist:'Чек-лист', noSteps:'Нет шагов.'
    }
  };
  const kinds=['task','deferred','decision','reading'];
  const mounts=new WeakMap();
  let sequence=0;
  const el=(tag,cls,text)=>{
    const n=document.createElement(tag);if(cls)n.className=cls;if(text!==undefined)n.textContent=String(text);return n;
  };
  const urlOK=s=>{
    if(typeof s!=='string'||!/^https?:\/\/[^/?#]+/i.test(s)||/[\\\s]/u.test(s)||[...s].some(c=>/\p{Cc}|[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(c)))return false;
    try {const u=new URL(s),authority=s.split('://')[1].split(/[/?#]/)[0];return !!u.hostname&&!u.username&&!u.password&&!authority.includes('@')&&new TextEncoder().encode(s).length<=8192&&u.href.length<=8192;}
    catch{return false;}
  };
  const idOK=n=>Number.isSafeInteger(n)&&n>0;
  const textOK=(s,limit,nonempty=true)=>typeof s==='string'&&(!nonempty||!!s.trim())&&
    new TextEncoder().encode(s).length<=limit&&!/\p{Cc}|[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(s);
  const localInput=seconds=>{
    if(seconds==null)return '';
    const d=new Date(seconds*1000);if(Number.isNaN(d.valueOf()))return '';
    const pad=n=>String(n).padStart(2,'0');
    return String(d.getFullYear()).padStart(4,'0')+'-'+pad(d.getMonth()+1)+'-'+pad(d.getDate())+'T'+pad(d.getHours())+':'+pad(d.getMinutes())+':'+pad(d.getSeconds());
  };
  const fields=data=>{
    switch(data.kind){
      case 'task':return [data.title,...data.checklist.map(x=>x.text)];
      case 'deferred':return [data.title,data.url,data.context];
      case 'decision':return [data.title,...data.rows.flatMap(x=>[x.option,x.criterion,x.value,x.source_url||''])];
      case 'reading':return [data.title,data.url];
      default:return [];
    }
  };
  function mount(root,{language='en',send,openAnnotation}={}){
    mounts.get(root)?.destroy();
    const lang=language==='ru'?'ru':'en',t=copies[lang],locale=lang==='ru'?'ru-RU':'en-GB';
    let state={private_mode:true,items:[]},mode='unfinished',pending=null,draft=null,confirm=null,dead=false,lastList='';
    const ui=el('section','lr-work-items');ui.lang=lang;root.replaceChildren(ui);
    const heading=el('h2','',t.heading),lead=el('p','wi-muted',t.lead);
    const unavailable=el('p','wi-private',t.private);unavailable.setAttribute('role','status');
    const content=el('div','wi-content');ui.append(heading,lead,unavailable,content);
    const nav=el('nav','wi-buttons');nav.setAttribute('aria-label',t.heading);
    const status=el('p','wi-status');status.setAttribute('role','status');
    const controls=el('div','wi-controls'),createBar=el('div','wi-buttons'),editHost=el('div','wi-editor'),list=el('section','wi-list');
    const search=el('input','wi-search');search.type='search';search.maxLength=512;search.placeholder=t.search;search.setAttribute('aria-label',t.search);
    const budget=el('input');budget.type='number';budget.min='0';budget.max='65535';budget.step='1';budget.value='30';
    const bWrap=el('label','wi-budget');bWrap.append(el('span','',t.available),budget);
    const hint=el('p','wi-muted',t.readingHint);
    controls.append(search,bWrap);content.append(nav,controls,hint,createBar,editHost,status,list);
    function btn(label,fn,cls=''){
      const b=el('button',cls,label);b.type='button';b.addEventListener('click',fn);return b;
    }
    const tabButtons=new Map(),addButtons=new Map();
    for(const kind of ['unfinished',...kinds]){
      const b=btn(t[kind],()=>{mode=kind;confirm=null;render(true);});b.dataset.wiMode=kind;tabButtons.set(kind,b);nav.append(b);
    }
    for(const [kind,key] of [['task','newTask'],['deferred','newDeferred'],['decision','newDecision'],['reading','newReading']]){
      const b=btn(t[key],()=>begin(kind,null,b),'wi-new');addButtons.set(kind,b);createBar.append(b);
    }
    search.addEventListener('input',()=>{confirm=null;render(true);});
    budget.addEventListener('input',()=>render(true));

    function safe(){
      return !dead&&state.private_mode===false;
    }
    // Native suggestions must be explicit about omissions and never contain a raw query or fragment.
    function pageAvailable(){
      return typeof state.active_address_shortened==='boolean'&&urlOK(state.active_url)&&!/[?#]/.test(state.active_url);
    }
    function entry(id){
      return state.items.find(x=>x.id===id);
    }
    function dispatch(mutation,goalContext){
      if(!safe()||pending)return;
      const request=++sequence;
      const focus=document.activeElement;
      pending={request,editor:!!draft,focus,focusId:focus?.closest('[data-work-id]')?.dataset.workId,focusKey:focus?.dataset.wiAction};
      status.textContent=t.pending;
      render(true);
      try{if(goalContext!==undefined)send('goal_edit',{request,context_key:goalContext,edit:mutation});else send('work_items_mutate',{request,mutation});}
      catch{ack({request,ok:false});}
    }
    function open(item,index){
      if(!safe()||pending||draft)return;
      const current=entry(item.id);
      if(!current||current.revision!==item.revision)return;
      const data=current.data;
      if(index===undefined){
        if(!['deferred','reading'].includes(data.kind)||!urlOK(data.url))return;
        send('work_items_open',{id:item.id,revision:item.revision});
      }else{
        if(data.kind!=='decision'||!urlOK(data.rows[index]?.source_url))return;
        send('work_items_open',{id:item.id,revision:item.revision,source_index:index});
      }
    }
    const dateLabel=s=>{
      const d=new Date(s*1000);return Number.isNaN(d.valueOf())?'':d.toLocaleString(locale);
    };
    function card(item){
      const d=item.data,c=el('article','wi-card');c.dataset.workId=String(item.id);c.dataset.workRevision=String(item.revision);
      const bar=el('div','wi-card-head');bar.append(el('span','wi-kind',t[d.kind]));
      if(item.done)bar.append(el('span','wi-badge',t.completed));
      c.append(bar,el('h3','',d.title));
      const commands=el('div','wi-buttons');
      const action=(label,fn,key)=>{
        const b=btn(label,fn);b.dataset.wiAction=key;b.disabled=!!(pending||draft);return b;
      };
      if(d.kind==='task'){
        const g=state.goal_edit, context=state.context_key;
        if(!item.done && typeof context==='string' && g && Number.isSafeInteger(g.revision) && g.revision>=0){
          const change=(op,withTab=false)=>()=>{
            if(!safe()||draft||pending||state.context_key!==context||state.goal_edit?.revision!==g.revision||entry(item.id)?.revision!==item.revision||
              (withTab&&state.goal_edit?.tab!==g.tab))return;
            dispatch({op,goal:item.id,item_revision:item.revision,revision:g.revision,...(withTab?{tab:g.tab}:{})},context);
          };
          if(g.goal===item.id){
            bar.append(el('span','wi-badge',t.goalHere));
            c.append(el('p','wi-muted',t.linkedTabs+': '+(g.linked?.join(', ')||t.none)));
            commands.append(action(t.pauseGoal,change('pause'),'pause-goal'));
            if(idOK(g.tab))commands.append(action(g.marked?t.unlinkGoal:g.other?t.relinkGoal:t.linkGoal,
              change(g.marked?'unlink':'link',true),g.marked?'unlink-goal':'link-goal'));
          }else commands.append(action(t.activate,change('select'),'activate-goal'));
        }
        const steps=el('ul','wi-steps');
        for(const step of d.checklist){
          const row=el('li','',step.text);row.classList.toggle('wi-checked',step.checked);
          row.prepend(el('span','wi-step-mark',step.checked?'✓ ':'○ '));
          const stateText=el('span','wi-sr-only',step.checked?(lang==='ru'?'Выполнено: ':'Completed: '):(lang==='ru'?'Не выполнено: ':'Not completed: '));
          row.prepend(stateText);steps.append(row);
        }
        if(d.checklist.length)c.append(steps);
      }else if(d.kind==='deferred'||d.kind==='reading'){
        c.append(el('p','wi-url',d.url));
        if(d.kind==='deferred'){
          if(d.context)c.append(el('p','',d.context));
          if(d.due_at!=null){
            if(Number.isSafeInteger(state.now)&&d.due_at<=state.now&&!item.done)c.append(el('span','wi-badge wi-due',t.due));
            c.append(el('p','wi-muted',t.scheduled+': '+dateLabel(d.due_at)));
          }else c.append(el('p','wi-muted',t.contextOnly));
        }else c.append(el('p','wi-muted',d.minutes==null?t.unknown:t.known+': '+d.minutes+' '+t.mins));
        if(urlOK(d.url))commands.append(action(t.open,()=>open(item),'open'));
      }else if(d.kind==='decision'){
        const table=el('div','wi-comparison');table.setAttribute('aria-label',t.compare);
        d.rows.forEach((row,index)=>{
          const group=el('div','wi-row');
          const dl=el('dl','wi-cells');
          for(const [label,value] of [[t.option,row.option],[t.criterion,row.criterion],[t.value,row.value],[t.sourceUrl,row.source_url]]){
            if(value==null)continue;
            dl.append(el('dt','',label),el('dd',label===t.sourceUrl?'wi-url':'',value));
          }
          group.append(dl);
          if(urlOK(row.source_url))group.append(action(t.source+' '+(index+1),()=>open(item,index),'source-'+index));
          table.append(group);
        });c.append(table);
      }
      commands.append(action(t.edit,()=>begin(d.kind,item),'edit'),
        action(item.done?t.reopen:t.complete,()=>dispatch({op:'set_done',id:item.id,revision:item.revision,done:!item.done}),'done'));
      if(confirm?.id===item.id&&confirm.revision===item.revision){
        commands.append(el('span','wi-muted',t.removeQuestion),
          action(t.confirm,()=>{confirm=null;dispatch({op:'remove',id:item.id,revision:item.revision});},'confirm'),
          action(t.cancel,()=>{confirm=null;render(true);},'cancel-delete'));
      }else commands.append(action(t.delete,()=>{confirm={id:item.id,revision:item.revision};render(true);list.querySelector('[data-work-id="'+item.id+'"] [data-wi-action="confirm"]')?.focus();},'delete'));
      c.append(commands);return c;
    }
    function listRender(restoreActionFocus=true){
      const q=search.value.trim().toLowerCase(),b=budget.valueAsNumber,queryValid=textOK(search.value,512,false);
      const filtered=state.items.filter(x=>queryValid&&(mode==='unfinished'?!x.done:x.data.kind===mode)&&
        fields(x.data).some(s=>String(s).toLowerCase().includes(q)));
      const focus=restoreActionFocus?document.activeElement:null;
      const focusedCard=focus?.closest('[data-work-id]');
      const focusId=focusedCard?.dataset.workId,key=focus?.dataset.wiAction;
      const revision=focusedCard?.dataset.workRevision;
      list.replaceChildren();
      if(mode==='reading'){
        const valid=Number.isInteger(b)&&b>=0&&b<=65535;
        let total=0;
        const fits=[],outside=[],unknown=[],done=[];
        // Planning is only a view. An unfinished article that doesn't fit may
        // still be edited, opened or completed directly from the reading queue.
        for(const item of filtered){
          const n=item.data.minutes;
          if(item.done)done.push(item);
          else if(n==null)unknown.push(item);
          else if(valid&&Number.isInteger(n)&&n>0&&n<=b-total){total+=n;fits.push(item);}
          else outside.push(item);
        }
        list.append(el('p','wi-plan',valid?t.planned+': '+total+' / '+b+' '+t.mins:t.invalidBudget));
        function group(label,items){
          if(!items.length)return;
          const region=el('section','wi-reading-group');region.setAttribute('aria-label',label);
          region.append(el('h3','wi-section-label',label),...items.map(card));list.append(region);
        }
        group(t.planned,fits);
        group(valid?t.outsideGroup:t.unplannedGroup,outside);
        group(t.unknownGroup,unknown);
        group(t.completedGroup,done);
        if(!filtered.length)list.append(el('p','wi-empty',t.empty));
      }else{
        list.append(...filtered.map(card));
        const annotations=mode==='unfinished'&&queryValid&&Array.isArray(state.annotations)
          ?state.annotations.slice(0,128).filter(id=>idOK(id)&&(t.annotation+' #'+id).toLowerCase().includes(q)):[];
        if(annotations.length){
          list.append(el('h3','wi-section-label',t.annotated));
          const refs=el('ul','wi-steps');
          const context=state.context_key;
          for(const id of annotations){
            const label=t.annotation+' #'+id,ref=el('li');ref.dataset.annotatedId=String(id);
            if(typeof openAnnotation==='function'&&typeof context==='string'){
              const link=btn(label,()=>{if(safe()&&!pending&&!draft&&state.context_key===context&&state.annotations.includes(id))openAnnotation(context,id);});
              link.disabled=!!(pending||draft);ref.append(link);
            }else ref.textContent=label;
            refs.append(ref);
          }
          list.append(refs);
        }
        if(!filtered.length&&!annotations.length)list.append(el('p','wi-empty',t.empty));
      }
      if(focusId&&key){
        const next=[...list.querySelectorAll('[data-wi-action]')].find(x=>x.dataset.wiAction===key&&x.closest('[data-work-id]').dataset.workId===focusId);
        // A changed revision may replace a navigation target, notably a decision
        // row at the same index. Never carry a focused Open into that change.
        const navigates=key==='open'||key.startsWith('source-');
        if(next&&!next.disabled&&(!navigates||next.closest('[data-work-id]').dataset.workRevision===revision))next.focus({preventScroll:true});
        else if(!draft&&!pending)tabButtons.get(mode).focus({preventScroll:true});
      }
    }
    function render(force=false,restoreActionFocus=true){
      const enabled=safe();
      lead.hidden=!enabled;unavailable.hidden=enabled;content.hidden=!enabled;
      for(const [k,b] of tabButtons)b.setAttribute('aria-pressed',String(mode===k));
      for(const [k,b] of addButtons){b.hidden=mode!=='unfinished'&&mode!==k;b.disabled=!!(pending||draft);}
      bWrap.hidden=hint.hidden=mode!=='reading';
      if(!enabled){list.replaceChildren();lastList='';return;}
      if(draft){draft.fieldset.disabled=!!pending;draft.refreshPage?.();}
      const dueIds=state.items.filter(x=>!x.done&&x.data.kind==='deferred'&&x.data.due_at!=null&&Number.isSafeInteger(state.now)&&x.data.due_at<=state.now).map(x=>x.id);
      const signature=JSON.stringify([state.context_key,state.goal_edit,state.annotations,mode,state.items,dueIds,search.value,budget.value,!!pending,!!draft,confirm]);
      if(force||signature!==lastList){lastList=signature;listRender(restoreActionFocus);}
    }
    function input(label,opts={}){
      const f=el('label','wi-field');f.append(el('span','',label));
      const n=el('input');n.type=opts.type||'text';n.autocomplete='off';
      if(opts.required)n.required=true;if(opts.maxLength)n.maxLength=opts.maxLength;
      if(opts.min!==undefined)n.min=String(opts.min);if(opts.max!==undefined)n.max=String(opts.max);
      if(opts.step!==undefined)n.step=String(opts.step);if(opts.value!=null)n.value=String(opts.value);
      f.append(n);return {f,n};
    }
    // Review is local to one input and its exact current address. A saved
    // unchanged address needs no new consent; another row never inherits it.
    function addressReview(input,initialValue){
      const label=el('label','wi-check'),check=el('input');check.type='checkbox';label.append(check,el('span','',t.reviewLink));
      let reviewed=null;
      const needsReview=()=>input.value!==(initialValue||'')&&/[?#]/.test(input.value);
      const reset=()=>{reviewed=null;check.checked=false;label.hidden=!needsReview();};
      input.addEventListener('input',reset);check.addEventListener('change',()=>{reviewed=check.checked?input.value:null;});
      const validate=()=>{
        if(!needsReview()||(check.checked&&reviewed===input.value))return true;
        reset();check.focus();return false;
      };
      reset();return {label,check,reset,validate};
    }
    function closeDraft(restoreFocus=true){
      const from=draft?.from,id=draft?.id;
      draft=null;editHost.replaceChildren();render(true);
      if(!restoreFocus)return;
      if(from?.isConnected&&!from.disabled&&!from.hidden)from.focus({preventScroll:true});
      else (id&&list.querySelector('[data-work-id="'+id+'"] [data-wi-action="edit"]')||tabButtons.get(mode)).focus({preventScroll:true});
    }
    function begin(kind,item,from){
      if(!safe()||pending||draft)return;
      if(item&&entry(item.id)?.revision!==item.revision)return;
      mode=kind;confirm=null;status.textContent='';
      const data=item?.data||{kind,title:'',url:'',context:'',due_at:null,minutes:null,checklist:[],rows:[]};
      const form=el('form','wi-form');form.setAttribute('aria-label',item?t.editing:t.creating);
      const fieldset=el('fieldset','wi-fields');fieldset.append(el('legend','',item?t.editing:t.creating));form.append(fieldset);
      const title=input(t.title,{required:true,maxLength:512,value:data.title});
      fieldset.append(title.f);
      const draftRows=[];
      draft={id:item?.id,revision:item?.revision,kind,fieldset,from,form};
      let url,context,due,minutes,reviewAddress,initialDue;
      if(kind==='deferred'||kind==='reading'){
        url=input(t.url,{type:'url',required:true,maxLength:8192,value:data.url});
        const warning=el('p','wi-muted',t.shortenedHint),preview=el('p','wi-url');
        const review=addressReview(url.n,data.url);reviewAddress=review.validate;
        const usePage=btn(t.current,()=>{
          if(!safe()||pending||!pageAvailable())return;
          url.n.value=state.active_url;review.reset();
          if(!title.n.value.trim()&&textOK(state.active_title,512))title.n.value=state.active_title;
        });
        draft.refreshPage=()=>{
          const available=pageAvailable(),shortened=available&&state.active_address_shortened;
          warning.hidden=!shortened;preview.hidden=!available;
          preview.textContent=available?state.active_url:'';
          usePage.textContent=shortened?t.shortened:t.current;usePage.disabled=!!pending||!available;
        };
        fieldset.append(url.f,review.label,warning,preview,usePage);
        if(kind==='deferred'){
          context=input(t.context,{maxLength:2048,value:data.context});
          initialDue=localInput(data.due_at);
          due=input(t.time,{type:'datetime-local',step:1,value:initialDue,max:'9999-12-31T23:59:59'});
          fieldset.append(context.f,due.f,el('p','wi-muted',t.timeHint));
        }else{
          minutes=input(t.minutes,{type:'number',min:1,max:65535,step:1,value:data.minutes});
          fieldset.append(minutes.f,el('p','wi-muted',t.minutesHint));
        }
      }
      if(kind==='task'||kind==='decision'){
        const rows=el('div','wi-form-rows'),isTask=kind==='task',maximum=isTask?32:64;
        const add=btn(isTask?t.addStep:t.addRow,()=>addRow(null,true));fieldset.append(rows,add);
        const renumber=()=>{
          draftRows.forEach((r,i)=>{
            for(const [label,base] of r.labels)label.textContent=base+' '+(i+1);
            if(r.check)r.check.setAttribute('aria-label',t.step+' '+(i+1)+' '+t.checked);
            if(r.review)r.review.check.setAttribute('aria-label',(lang==='ru'?'Строка ':'Row ')+(i+1)+': '+t.reviewLink);
            r.remove.setAttribute('aria-label',(isTask?t.removeStep:t.removeRow)+' '+(i+1));
          });add.disabled=draftRows.length>=maximum;
        };
        function addRow(row,focus=false){
          if(draftRows.length>=maximum)return;
          const wrap=el('div','wi-form-row'),labels=[];
          const make=(base,opts)=>{const f=input(base,opts);labels.push([f.f.firstChild,base]);wrap.append(f.f);return f.n;};
          const r={wrap,labels};
          if(isTask){
            r.text=make(t.step,{required:true,maxLength:512,value:row?.text});
            const label=el('label','wi-check');r.check=el('input');r.check.type='checkbox';r.check.checked=!!row?.checked;
            label.append(r.check,el('span','',t.completed));wrap.append(label);
          }else{
            r.option=make(t.option,{required:true,maxLength:256,value:row?.option});
            r.criterion=make(t.criterion,{required:true,maxLength:256,value:row?.criterion});
            r.value=make(t.value,{required:true,maxLength:1024,value:row?.value});
            r.source=make(t.sourceUrl,{type:'url',maxLength:8192,value:row?.source_url});
            r.review=addressReview(r.source,row?.source_url);wrap.append(r.review.label);
          }
          r.remove=btn(isTask?t.removeStep:t.removeRow,()=>{
            const i=draftRows.indexOf(r);draftRows.splice(i,1);wrap.remove();renumber();add.focus();
          });wrap.append(r.remove);draftRows.push(r);rows.append(wrap);renumber();
          if(focus)(r.text||r.option).focus();
        }
        for(const row of isTask?data.checklist:data.rows)addRow(row);
        if(!isTask&&!draftRows.length)addRow(null);
      }
      const row=el('div','wi-buttons');
      const submit=el('button','wi-primary',t.save);submit.type='submit';row.append(submit,btn(t.cancel,()=>{status.textContent='';closeDraft();}));fieldset.append(row);
      form.addEventListener('submit',e=>{
        e.preventDefault();if(!safe()||pending||!draft||draft.form!==form)return;
        let value={kind,title:title.n.value};
        if(!textOK(value.title,512)){status.textContent=t.invalidFields;return;}
        if(kind==='task'){
          value.checklist=draftRows.map(r=>({text:r.text.value,checked:r.check.checked}));
          if(!value.checklist.every(x=>textOK(x.text,512))){status.textContent=t.invalidFields;return;}
        }else if(kind==='decision'){
          value.rows=draftRows.map(r=>({option:r.option.value,criterion:r.criterion.value,value:r.value.value,source_url:r.source.value||null}));
          if(!value.rows.length||!value.rows.every(x=>textOK(x.option,256)&&textOK(x.criterion,256)&&textOK(x.value,1024))){status.textContent=t.invalidFields;return;}
          if(value.rows.some(x=>x.source_url!==null&&!urlOK(x.source_url))){status.textContent=t.invalidUrl;return;}
          if(!draftRows.every(r=>r.review.validate()))return;
        }else{
          value.url=url.n.value;
          if(!urlOK(value.url)){status.textContent=t.invalidUrl;return;}
          if(!reviewAddress())return;
          if(kind==='deferred'){
            value.context=context.n.value;
            const entered=due.n.value.length===16?due.n.value+':00':due.n.value;
            // A repeated local hour can represent two different UTC deadlines.
            // Editing other fields must not reparse an unchanged saved time.
            value.due_at=due.n.value?(entered===initialDue?data.due_at:new Date(due.n.value).valueOf()/1000):null;
            if(!textOK(value.context,2048,false)||(!value.context.trim()&&value.due_at===null)||(value.due_at!==null&&localInput(value.due_at)!==entered)||
                (value.due_at!==null&&(!Number.isSafeInteger(value.due_at)||value.due_at<0||value.due_at>253402300799))){
              status.textContent=t.choose;return;
            }
          }else{value.minutes=minutes.n.value===''?null:minutes.n.valueAsNumber;}
        }
        dispatch(item?{op:'replace',id:item.id,revision:item.revision,data:value}:{op:'create',data:value});
      });
      editHost.replaceChildren(form);render(true);title.n.focus();
    }
    function update(next){
      if(dead)return;
      let contextChanged=false,ownedFocus=false;
      if(!next||next.private_mode!==false){
        state={private_mode:true,items:[]};pending=draft=confirm=null;editHost.replaceChildren();search.value='';budget.value='30';mode='unfinished';status.textContent='';
      }else{
        if(state.private_mode===false&&state.context_key!==next.context_key){
          contextChanged=true;ownedFocus=ui.contains(document.activeElement);
          pending=draft=confirm=null;editHost.replaceChildren();search.value='';budget.value='30';mode='unfinished';status.textContent='';
        }
        // The host is authoritative. Ignore malformed records rather than render arbitrary structures.
        const items=(Array.isArray(next.items)?next.items:[]).filter(x=>x&&idOK(x.id)&&idOK(x.revision)&&typeof x.done==='boolean'&&
          x.data&&typeof x.data.title==='string'&&kinds.includes(x.data.kind)&&
          (x.data.kind!=='task'||Array.isArray(x.data.checklist))&&(x.data.kind!=='decision'||Array.isArray(x.data.rows)));
        state={...next,items};if(confirm&&entry(confirm.id)?.revision!==confirm.revision)confirm=null;
      }
      // The same profile-local item ID can appear in both contexts. Never
      // transplant a focused action (especially Open) to the new workspace.
      // Only focus an inert navigation control when this component previously
      // owned focus and is visible; never steal an outside control's focus.
      render(contextChanged,!contextChanged);
      const target=tabButtons.get(mode);
      if(contextChanged&&ownedFocus&&safe()&&target?.getClientRects().length)target.focus({preventScroll:true});
    }
    function ack(result){
      if(!safe()||!pending||pending.request!==result?.request)return;
      const prior=pending,active=document.activeElement;
      // Disabled pending controls can leave focus on the document body.
      // Restore that lost focus, but do not override a newly focused control.
      const restore=active===document.body||active===prior.focus;
      pending=null;status.textContent=result.ok===true?t.saved:t.refused;
      if(result.ok===true&&prior.editor){closeDraft(restore);return;}
      render(true);
      if(restore){
        if(prior.editor&&draft)draft.form.querySelector('button[type=submit]')?.focus();
        else if(prior.focusId){
          const key=prior.focusKey==='confirm'?'delete':prior.focusKey;
          const button=list.querySelector('[data-work-id="'+prior.focusId+'"] [data-wi-action="'+key+'"]');
          (button||tabButtons.get(mode)).focus({preventScroll:true});
        }
      }
    }
    function destroy(){
      if(dead)return;dead=true;pending=draft=confirm=null;state={private_mode:true,items:[]};lastList='';list.replaceChildren();editHost.replaceChildren();search.value='';status.textContent='';ui.replaceChildren();ui.remove();
      if(mounts.get(root)===api)mounts.delete(root);
    }
    function focusGoal(){
      if(!safe()||pending||draft||!idOK(state.goal_edit?.goal))return;
      mode='task';search.value='';confirm=null;render(true);
      list.querySelector('[data-work-id="'+state.goal_edit.goal+'"] [data-wi-action="pause-goal"]')?.focus();
    }
    const api={update,ack,destroy,focusGoal,hasDraft:()=>!!draft||!!pending};mounts.set(root,api);render(true);return api;
  }
  window.LiteRustWorkItems={mount};
})();
