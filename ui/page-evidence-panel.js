// Trusted toolbar only. Website text is assigned to textContent, never HTML.
(() => {
  'use strict';
  // Inputs have already passed the native literal/byte limits. Compare Unicode
  // code points exactly (no normalization). Bound both LCS work and DOM size;
  // over budget, show the single differing block between equal edges instead.
  function diffText(left,right){
    const a=Array.from(left),b=Array.from(right);
    let head=0,ae=a.length,be=b.length;
    while(head<ae&&head<be&&a[head]===b[head])head++;
    while(head<ae&&head<be&&a[ae-1]===b[be-1]){ae--;be--}
    const prefix=a.slice(0,head).join(''),suffix=a.slice(ae).join('');
    const n=ae-head,m=be-head;
    const block=(v,end)=>[[false,prefix],[true,v.slice(head,end).join('')],[false,suffix]];
    const coarse=()=>({saved:block(a,ae),current:block(b,be),coarse:true});
    if(!n||!m)return {saved:block(a,ae),current:block(b,be),coarse:false};
    const stride=m+1;
    if((n+1)*stride>65536)return coarse();
    const lcs=new Uint16Array((n+1)*stride);
    for(let i=n-1;i>=0;i--)for(let j=m-1;j>=0;j--){
      const k=i*stride+j;
      lcs[k]=a[head+i]===b[head+j]?lcs[k+stride+1]+1:Math.max(lcs[k+stride],lcs[k+1]);
    }
    const saved=[],current=[];
    function push(runs,changed,value){
      if(!value)return;
      const last=runs.at(-1);
      if(last&&last[0]===changed)last[1]+=value;else runs.push([changed,value]);
    }
    push(saved,false,prefix);push(current,false,prefix);
    for(let i=0,j=0;i<n||j<m;){
      if(i<n&&j<m&&a[head+i]===b[head+j]){
        push(saved,false,a[head+i++]);push(current,false,b[head+j++]);
      }else if(i<n&&(j===m||lcs[(i+1)*stride+j]>=lcs[i*stride+j+1]))push(saved,true,a[head+i++]);
      else push(current,true,b[head+j++]);
      if(saved.length>64||current.length>64)return coarse();
    }
    push(saved,false,suffix);push(current,false,suffix);
    return {saved,current,coarse:false};
  }
  window.LiteRustPageEvidence={mount(root,options){
    const {quick,badge,send,openPanel}=options,en=options.language==='en';
    const t=(ru,english)=>en?english:ru;
    const routeMessages={
        quote_missing:t('Точной цитаты нет. Найдите часть текста вручную (Ctrl+F).','No exact quote. Search manually for part of the text (Ctrl+F).'),
        quote_ambiguous:t('Есть несколько совпадений. Выберите нужное вручную (Ctrl+F).','Several matches. Choose the intended one manually (Ctrl+F).'),
        candidate_prefix:t('Найдены только первые три слова: это подсказка, исходная цитата не подтверждена. Найдите их вручную (Ctrl+F).','Try the first three saved words (Ctrl+F). They occur on the page, but the original quote is not confirmed.'),
        route_manual:t('Страница не подтверждена. Откройте исходную страницу вручную и найдите часть цитаты (Ctrl+F).','Page not verified. Open the original page yourself and search for part of the quote (Ctrl+F).'),
        route_capacity:t('Не удалось открыть новую вкладку. Освободите вкладку или откройте страницу вручную (Ctrl+F).','Could not open a new tab. Free a tab or open the page yourself and search (Ctrl+F).'),
    };
    const element=(tag,text,attr)=>{const n=document.createElement(tag);if(text!==undefined)n.textContent=text;
      if(attr)n.dataset.evidence=attr;return n};
    const btn=(label,attr,click)=>{const n=element('button',label,attr);n.type='button';n.onclick=click;return n};
    let state={scope:null,can_capture:false,entries:[]},counter=0,waiting=null,operation={kind:'quote'},output=null;
    let draft=new Map(),armed=null,renderKey='',preparedKind=null;
    const labels={
      quote:t('Выделить и сохранить цитату','Select and save quote'),
      live_bookmark:t('Выделить и сохранить закладку','Select and save live bookmark'),
      snapshot:t('Снимок видимого текста','Visible text snapshot'),
      compare_selection:t('Выделить актуальный текст для сравнения','Select current text to compare'),
      compare_snapshot:t('Сравнить открытый текстовый снимок','Compare open text snapshot'),
      locate:t('Найти цитату на открытой странице','Locate quote on open page')
    };
    const header=element('h2',t('Цитаты и снимки','Quotes and snapshots')),
      intro=element('p',t('Сохраняется только явно выбранный текст или ограниченный видимый текст открытой страницы. Это не скриншот, не цена в реальном времени и не автоматическая проверка сайта.','Only explicit selection or bounded visible text of the open page is saved. Not a screenshot, a live price, or automatic page monitoring.'));
    const actions=element('div'),notice=element('p','', 'notice'),preview=element('section'),comparison=element('section',undefined,'comparison'),list=element('section');
    notice.setAttribute('aria-live','polite');notice.setAttribute('role','status');comparison.hidden=true;
    comparison.setAttribute('role','region');comparison.setAttribute('aria-label',t('Сравнение текста','Text comparison'));
    root.replaceChildren(header,intro,actions,notice,preview,comparison,list);
    root.classList.add('page-evidence-panel');
    function request(kind,extra={}){
      if(waiting||state.private_mode)return;
      clearOutput();notice.textContent='';
      const id=++counter;
      const compare=kind==='start'&&['compare_selection','compare_snapshot'].includes(operation.kind);
      waiting={id,scope:state.scope,compare,context:state.context,entry:operation.id,bookmark:preparedKind==='live_bookmark',
        removeId:kind==='remove'?extra.id:null};
      send('page_evidence',{command:{kind,request:id,...extra}});render();
    }
    const revisitLabels={
      present:t('Сохранённый текст найден на этой странице.','Saved text found on this page.'),
      missing:t('Сохранённый текст не найден в проверенной части страницы.','Saved text not found in the checked page text.'),
      unknown:t('Совпадение не подтверждено.','Match not verified.')
    };
    if(badge)badge.onclick=()=>{if(!badge.hidden&&!state.private_mode)openPanel('page-evidence')};
    function syncQuick(){
      if(badge){
        const k=state.revisit_badge,shown=!state.private_mode&&state.supported&&Object.hasOwn(revisitLabels,k);
        badge.hidden=!shown;
        badge.textContent=({missing:'☆!',present:'☆✓',unknown:'☆?'})[k]||'☆';
        badge.title=shown?t('Живые закладки: ','Live bookmarks: ')+revisitLabels[k]:'';
        badge.setAttribute('aria-label',badge.title);
      }
      const label=labels[operation.kind]||labels.quote;
      quick.title=label;quick.setAttribute('aria-label',label);
      quick.textContent=({quote:'❞',live_bookmark:'☆',snapshot:'▣',compare_selection:'≋',compare_snapshot:'≋',locate:'↪'})[operation.kind]||'❞';
      quick.disabled=!state.supported||!state.can_capture||state.private_mode||state.busy||!!waiting;
      quick.dataset.evidenceOperation=operation.kind;
    }
    function prepare(next,entryKind=null){
      if(state.private_mode||state.busy||waiting||!state.supported)return;
      clearOutput();operation=next;preparedKind=entryKind;syncQuick();openPanel(null);
      notice.textContent=t('Откройте исходную страницу и нажмите кнопку в верхней панели.','Open the source page and press the dedicated toolbar button.');options.notice?.(notice.textContent);
    }
    quick.onclick=()=>{if(!quick.disabled)request('start',{context:state.context,operation})};
    function code(text,kind){const n=element('pre',text,kind);n.dir='auto';return n}
    function addChoice(label,kind){actions.append(btn(label,'prepare-'+kind,()=>prepare({kind})))}
    addChoice(labels.quote,'quote');addChoice(labels.live_bookmark,'live_bookmark');addChoice(labels.snapshot,'snapshot');
    function clearOutput(){
      if(output){output=null;comparison.replaceChildren();comparison.hidden=true;notice.textContent=''}
    }
    // Called by the trusted toolbar on a real panel/document switch. Dropping
    // the request ID also rejects late replies after leave-and-return to A.
    function invalidateComparison(){
      clearOutput();
      if(waiting?.compare){waiting=null;notice.textContent='';render()}
    }
    function renderComparison(){
      comparison.replaceChildren();comparison.hidden=false;
      if(output.status==='same'){
        comparison.append(element('p',t('Буквальный текст совпадает.','The literal texts match.')));return;
      }
      const {saved,current,coarse}=diffText(output.comparison.saved,output.comparison.current);
      comparison.append(element('h3',t('Текст различается','Text differs')),element('p',coarse
        ?t('Показан блок между совпадающими началом и концом. Внутри блока могут быть совпадения.','The block between matching edges is marked. It may contain unchanged text.')
        :t('Различающиеся фрагменты подчёркнуты.','Changed text is underlined.')));
      for(const [label,runs] of [[t('Сохранённый','Saved'),saved],[t('Текущий','Current'),current]]){
        const pre=code('');pre.setAttribute('aria-label',label);
        for(const [changed,text] of runs)if(text)pre.append(changed?element('mark',text):document.createTextNode(text));
        comparison.append(element('p',label),pre);
      }
    }
    function render(){
      syncQuick();
      const key=JSON.stringify([state.scope,state.private_mode,state.supported,state.busy,!!waiting,state.offer,state.entries,armed]);
      if(renderKey===key)return;renderKey=key;
      preview.replaceChildren();list.replaceChildren();
      actions.hidden=state.private_mode||!state.supported;
      for(const button of actions.querySelectorAll('button'))button.disabled=state.busy||!!waiting;
      if(state.private_mode||!state.supported){
        list.append(element('p',state.private_mode?t('Недоступно в приватном окне.','Unavailable in a private window.'):t('Требуется поддерживаемый WebView2.','Requires supported WebView2.')));
        return
      }
      if(state.offer){
        const offer=state.offer;
        const save=btn(t('Подтвердить сохранение','Confirm save'),'save-preview',()=>request('confirm',{token:offer.token})),
          cancel=btn(t('Отменить','Cancel'),'cancel-preview',()=>{invalidateComparison();notice.textContent='';send('page_evidence',{command:{kind:'cancel',token:offer.token}});});
        save.disabled=state.busy||!!waiting;
        preview.append(element('h3',t('Проверьте точный текст и адрес','Review exact text and address')),code(offer.source,'preview-source'),code(offer.text,'preview-text'),save,cancel);
      }
      const entries=state.entries||[];
      if(!entries.length)list.append(element('p',t('Здесь будут сохранённые записи.','Saved entries appear here.')));
      for(const row of entries){
        const card=element('article'),heading=element('h3',(labels[row.kind]||row.kind)+' #'+row.id),
          source=code(row.source),literal=code(row.literal);
        card.dataset.evidenceId=String(row.id);heading.tabIndex=-1;
        const previous=row.annotation??null;
        let item=draft.get(row.id);
        if(!item||(!item.dirty&&item.previous!==previous)){item={previous,value:previous||'',dirty:false};draft.set(row.id,item)}
        const note=element('textarea');note.value=item.value;
        note.setAttribute('aria-label',t('Отдельная заметка к записи','Separate local annotation'));note.maxLength=4096;
        const save=btn(t('Сохранить заметку','Save annotation'),'save-note',()=>{
          request('annotation',{scope:state.scope,id:row.id,previous:item.previous,note:note.value.trim()?note.value:null});
        });
        save.disabled=state.busy||!!waiting||!item.dirty||item.previous!==previous;
        note.oninput=()=>{item.value=note.value;item.dirty=item.value!==(item.previous||'');save.disabled=state.busy||!!waiting||!item.dirty||item.previous!==previous};
        const compare=btn(t('Подготовить сравнение','Prepare comparison'),'prepare-compare',()=>prepare({kind:row.kind==='snapshot'?'compare_snapshot':'compare_selection',id:row.id},row.kind));
        compare.disabled=state.busy||!!waiting;
        card.append(heading,source,literal,compare);
        if(row.kind==='live_bookmark'){
          if(row.revisit_allowed===true){
            const enabled=row.revisit_enabled===true,scope=state.scope,id=row.id;
            const toggle=btn(t('Проверять при повторном открытии','Check on revisit'),'revisit-toggle',()=>{
              if(state.scope===scope && (state.entries||[]).some(e=>e.id===id&&e.revisit_allowed===true&&e.revisit_enabled===enabled))
                request('set_revisit',{scope,id,previous:enabled,enabled:!enabled});
            });
            toggle.setAttribute('aria-pressed',String(enabled));toggle.disabled=compare.disabled;
            card.append(element('p',t('Включайте только для несекретного адреса. При переходе из адресной строки или выборе открытой вкладки проверяется точный фрагмент. Фоновых запросов нет; новый текст не сохраняется. До 4 закладок на адрес.','Enable only for a non-sensitive address. Opening it from the address bar or selecting its loaded tab checks the exact saved text. No background requests or new text saved. Up to 4 bookmarks per address.')),toggle,
              element('p',enabled?revisitLabels[row.mark===true?'present':row.mark===false?'missing':'unknown']:t('Проверка выключена.','Revisit checking is off.'),'revisit-status'));
          }else card.append(element('p',t('Совпадение не подтверждено: автоматическая проверка этого адреса недоступна.','Match not verified: this address is not eligible for revisit checks.'),'revisit-status'));
        }
        if(row.kind!=='snapshot'){const locate=btn(t('Подготовить переход к цитате','Prepare locate quote'),'prepare-locate',()=>prepare({kind:'locate',id:row.id}));locate.disabled=compare.disabled;card.append(locate)}
        if(row.kind!=='snapshot'){
          if(row.reopenable===true){
            const scope=state.scope,id=row.id;
            const reopen=btn(t('Открыть в новой вкладке и найти цитату','Open in new tab and locate quote'),'reopen-quote',()=>{
              if(state.scope===scope&&state.entries.some(e=>e.id===id&&e.reopenable===true))request('reopen_quote',{scope,id});
            });
            reopen.disabled=compare.disabled;card.append(reopen);
          }else card.append(element('p',t('Автопереход недоступен: адрес сокращён или содержит параметры. Откройте исходную страницу вручную и найдите часть цитаты (Ctrl+F).','No automatic route: the address was shortened or contains parameters. Open the original page yourself and search for part of the quote (Ctrl+F).')));
        }
        card.append(note,save);
        if(item.previous!==previous)card.append(element('p',t('Заметка изменилась в другом окне.','Annotation changed in another window.')),btn(t('Обновить','Refresh'),'refresh-note',()=>{draft.delete(row.id);renderKey='';render()}));
        const rowScope=state.scope;
        const remove=btn(armed===row.id?t('Подтвердить удаление','Confirm remove'):t('Удалить запись','Remove entry'),'remove-entry',()=>{
          if(state.scope!==rowScope||!(state.entries||[]).some(e=>e.id===row.id))return;
          if(armed!==row.id){armed=row.id;renderKey='';render();return}
          request('remove',{scope:rowScope,id:row.id});armed=null
        });
        remove.disabled=state.busy||!!waiting;card.append(remove);
        list.append(card);
      }
    }
    function update(next){
      if(!next)return;
      // Revisit marks and other native updates can rebuild the list while
      // a user edits a local annotation. Only restore its focus in the same
      // profile/window scope; never transfer focus to a replacement record.
      const active=document.activeElement;
      const editing=state.scope===next.scope&&!next.private_mode&&next.supported&&
        list.contains(active)&&active.tagName==='TEXTAREA';
      const selection=editing?{id:active.closest('[data-evidence-id]')?.dataset.evidenceId,
        start:active.selectionStart,end:active.selectionEnd,direction:active.selectionDirection}:null;
      if(state.scope!==next.scope||next.private_mode||!next.supported){
        waiting=null;operation={kind:'quote'};draft.clear();armed=null;preparedKind=null;clearOutput();notice.textContent='';
      }
      if(waiting?.compare&&waiting.context!==next.context)invalidateComparison();
      if(output&&(next.context?next.context!==output.context:!(next.entries||[]).some(e=>e.id===output.entry)))clearOutput();
      state=next;
      for(const row of state.entries||[]){const item=draft.get(row.id);if(item && item.value===(row.annotation||'') && item.previous!==row.annotation){item.previous=row.annotation??null;item.dirty=false}}
      render();
      if(selection?.id&&!active.isConnected&&document.activeElement===document.body){
        const card=Array.from(list.children).find(n=>n.dataset.evidenceId===selection.id);
        const note=card?.querySelector('textarea');
        if(note){note.focus({preventScroll:true});note.setSelectionRange(selection.start,selection.end,selection.direction)}
      }
      options.afterUpdate?.(state)
    }
    function reply(data){
      if(!waiting||data?.request!==waiting.id||state.scope!==waiting.scope||state.private_mode)return;
      // Off-panel entry lists may be empty. Only the matching successful
      // native deletion can discard this record's uncommitted annotation.
      if(waiting.removeId!==null&&data.status==='saved'){
        if(data.removed?.scope!==waiting.scope||data.removed?.id!==waiting.removeId)return;
        draft.delete(waiting.removeId);
        state={...state,entries:(state.entries||[]).filter(e=>e.id!==waiting.removeId)};
      }
      const pending=waiting;waiting=null;clearOutput();
      const comparing=data.status==='same'||data.status==='different';
      // Never turn a non-comparison acknowledgement or malformed native
      // payload into a result. 32 Ki UTF-16 units also bounds decoded work.
      const valid=comparing&&pending.compare&&pending.context&&pending.context===state.context&&
        (data.status==='same'||['saved','current'].every(k=>typeof data.comparison?.[k]==='string'&&data.comparison[k].length<=32768));
      const known={saved:t('Сохранено.','Saved.'),preview:t('Проверьте фрагмент.','Review the evidence.'),located:t('Цитата найдена.','Quote located.'),same:t('Текущий текст совпадает.','Current text matches.'),different:t('Текст различается.','Text differs.'),
        ...routeMessages,
        stale:t('Контекст изменился. Повторите действие.','Context changed. Try again.'),limit:t('Превышен лимит; ничего не сохранено.','Limit exceeded; nothing saved.'),incomplete:t('Видимый текст нельзя подтвердить полностью.','Visible text cannot be verified completely.'),missing:t('Цитата отсутствует.','Quote not found.'),ambiguous:t('Цитата неоднозначна.','Quote is ambiguous.'),wrong_source:t('Откройте точный исходный адрес.','Open the exact saved address.'),save:t('Изменение не записано в профиль.','Change was not saved to the profile.')};
      if(valid){
        openPanel('page-evidence');
        output={status:data.status,comparison:data.comparison,context:pending.context,entry:pending.entry};
        renderComparison();
        notice.textContent=pending.bookmark&&data.status==='different'
          ?t('Живая закладка: выделенный текст отличается от сохранённого.','Live bookmark: the selected text differs from the saved text.')
          :known[data.status];
      }else{
        notice.textContent=(!comparing&&known[data.status])||t('Действие отклонено.','Action rejected.');
        options.notice?.(notice.textContent);
      }
      if(data.status==='preview')openPanel('page-evidence');
      if(data.status==='saved'){armed=null;operation={kind:'quote'};preparedKind=null;}
      renderKey='';render()
    }
    return {update,reply,invalidateComparison,hasDraft:()=>!!waiting||!!state.offer||Array.from(draft.values()).some(item=>item.dirty)}
  }};
})();
