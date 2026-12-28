// Local-only clean text preview: no clipboard, network, files, storage or logs.
// Heuristic matches are suggestions, never a guarantee that text is safe.
(() => {
  'use strict';
  const LIMIT=512*1024, MAX_HINTS=200, MAX_CANDIDATES=800;
  const encoder=new TextEncoder(), own=(v,k)=>Object.prototype.hasOwnProperty.call(v,k);
  const KINDS=new Set(['paragraph','heading1','heading2','bullet','number']);
  function fail(code){const e=new Error('Clean export: '+code);e.code=code;throw e;}
  function validText(v,max=LIMIT){
    if(typeof v!=='string'||v.length>max||v.includes('\0')||
      /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/.test(v))fail('invalid-text');
    if(encoder.encode(v).length>max)fail('size-limit');
    return v;
  }
  function shape(obj,keys){
    if(!obj||typeof obj!=='object'||Array.isArray(obj)||Object.keys(obj).some(k=>!keys.includes(k)))fail('invalid-document');
  }
  function array(v,min,max){
    if(!Array.isArray(v)||v.length<min||v.length>max)fail('invalid-document');
  }
  function normalized(s){return s.replace(/\r\n|\r/g,'\n');}
  function flattenDocument(doc,{includeImageAlt=false,language='ru'}={}){
    shape(doc,['title','blocks']);array(doc.blocks,1,2048);
    const title=validText(doc.title,512), pieces=[];
    let runs=0,cells=0,images=0,imageBytes=0,textBytes=encoder.encode(title).length,previous='',number=0;
    function checkedText(value,max=LIMIT){
      const s=validText(value,max);textBytes+=encoder.encode(s).length;
      if(textBytes>LIMIT)fail('size-limit');return s;
    }
    function inline(v){
      array(v,0,4096-runs);runs+=v.length;
      const text=[];
      for(const run of v){
        shape(run,['text','bold','italic','underline']);
        for(const key of ['bold','italic','underline'])if(own(run,key)&&typeof run[key]!=='boolean')fail('invalid-document');
        text.push(checkedText(run.text));
      }
      return text.join('');
    }
    if(title)pieces.push(title);
    for(const block of doc.blocks){
      if(block?.kind==='table'){
        shape(block,['kind','rows']);array(block.rows,1,40);array(block.rows[0],1,8);
        const cols=block.rows[0].length;
        cells+=block.rows.length*cols;if(cells>1024)fail('size-limit');
        const rows=[];
        for(const row of block.rows){
          array(row,cols,cols);
          const values=[];
          for(const cell of row){shape(cell,['runs']);values.push(inline(cell.runs));}
          rows.push(values.join('\t'));
        }
        pieces.push(rows.join('\n'));previous='';number=0;continue;
      }
      if(block?.kind==='image'){
        shape(block,['kind','png','alt']);
        // Validate the typed field bounds, but never decode or expose image data.
        const png=block.png,alt=checkedText(block.alt,512);
        if(typeof png!=='string'||!png.length||png.length%4||png.length>Math.ceil(128*1024/3)*4||
          !/^[A-Za-z0-9+/]+={0,2}$/.test(png))fail('invalid-document');
        const n=png.length/4*3-(png.endsWith('==')?2:png.endsWith('=')?1:0);
        imageBytes+=n;if(++images>4||n>128*1024||imageBytes>256*1024)fail('size-limit');
        if(includeImageAlt&&alt)pieces.push((language==='en'?'Image: ':'Изображение: ')+alt);
        previous='';number=0;continue;
      }
      shape(block,['kind','runs']);if(!KINDS.has(block.kind))fail('invalid-document');
      let text=inline(block.runs);
      const isList=block.kind==='bullet'||block.kind==='number';
      if(block.kind==='number'){number=previous==='number'?number+1:1;text=number+'. '+text;}
      else{number=0;if(block.kind==='bullet')text='• '+text;}
      if(isList&&previous===block.kind&&pieces.length){pieces[pieces.length-1]+='\n'+text;}
      else pieces.push(text);
      previous=block.kind;
    }
    if(encoder.encode(JSON.stringify(doc)).length>LIMIT)fail('size-limit');
    return validText(normalized(pieces.join('\n\n')));
  }

  function suggest(text){
    validText(text);
    const found=[];let limited=false;
    function add(start,end,kind){
      if(start>=end||['[REDACTED]','[СКРЫТО]'].includes(text.slice(start,end)))return;
      if(found.length>=MAX_CANDIDATES){limited=true;return;}
      found.push({start,end,kind});
    }
    // Common address forms only. Do not match partial local/domain words.
    const email=/[\p{L}\p{N}._%+-]{1,64}@[\p{L}\p{N}.-]{1,190}\.[\p{L}]{2,24}/gu;
    for(const m of text.matchAll(email)){
      const a=m.index,b=a+m[0].length;
      if(a&&/[\p{L}\p{N}._%+-]/u.test(text[a-1])||b<text.length&&/[\p{L}\p{N}-]/u.test(text[b]))continue;
      add(a,b,'email');
    }
    const phones=/\+?[0-9][0-9 ().-]{5,30}[0-9]/g;
    for(const m of text.matchAll(phones)){
      const value=m[0],start=m.index,end=start+value.length,digits=value.replace(/\D/g,'').length;
      if(digits<7||digits>15||/^\d{1,4}[-.]\d{1,2}[-.]\d{1,4}$/.test(value)||
        !/[+ ()-]/.test(value)&&digits<10||
        /[0-9]/.test(text[start-1]||'')||/[0-9]/.test(text[end]||''))continue;
      add(start,end,'phone');
    }
    const assignments=/\b(api[_ -]?key|access[_ -]?token|refresh[_ -]?token|auth[_ -]?token|client[_ -]?secret|private[_ -]?key|password|passwd|secret|token|authorization|key)\b["']?[ \t]{0,16}[:=][ \t]{0,16}/gi;
    let assignment;
    while((assignment=assignments.exec(text))){
      const m=assignment;
      let a=m.index+m[0].length,b=a;
      if(m[1].toLowerCase()==='authorization'){
        const scheme=/^(?:Bearer|Basic)[ \t]{1,16}/i.exec(text.slice(a,a+32));if(scheme)a+=scheme[0].length;
      }
      const quote=text[a];
      if(quote==='"'||quote==="'"){
        a++;b=a;
        while(b<text.length&&text[b]!=='\r'&&text[b]!=='\n'&&text[b]!==quote){
          if(text[b]==='\\'&&b+1<text.length&&text[b+1]!=='\n'&&text[b+1]!=='\r')b+=2;
          else b++;
        }
      }else{
        b=a;while(b<text.length&&!/[\s,;{}[\]&"'<>]/.test(text[b]))b++;
      }
      add(a,b,'secret');assignments.lastIndex=Math.max(assignments.lastIndex,b);
    }
    // Only inspect literal HTTP(S) text; never instantiate a browser URL or fetch.
    const starts=/https?:\/\//gi;let match;
    while((match=starts.exec(text))){
      const start=match.index;let stop=starts.lastIndex;
      while(stop<text.length&&!/[\s<>"'\x60]/.test(text[stop]))stop++;
      starts.lastIndex=stop;
      const segment=text.slice(start,stop),q=segment.indexOf('?'),hash=segment.indexOf('#');
      if(q<0||hash>=0&&hash<q)continue;
      const query=start+q,end=hash>=0?start+hash:stop;
      let at=query+1;
      while(at<end){
        let next=at;while(next<end&&text[next]!=='&')next++;
        const equal=text.slice(at,next).indexOf('=');
        if(equal>=0)add(at+equal+1,next,'query');
        at=next+1;
      }
    }
    found.sort((a,b)=>a.start-b.start||b.end-a.end||a.kind.localeCompare(b.kind));
    const ranges=[];
    for(const hint of found){
      const last=ranges.at(-1);
      if(last&&hint.start<last.end){
        last.end=Math.max(last.end,hint.end);
        if(!last.kinds.includes(hint.kind))last.kinds.push(hint.kind);
      }else ranges.push({start:hint.start,end:hint.end,kinds:[hint.kind]});
    }
    if(ranges.length>MAX_HINTS)limited=true;
    return {ranges:ranges.slice(0,MAX_HINTS),limited};
  }
  function splitSurrogate(text,index){
    if(index<=0||index>=text.length)return false;
    const a=text.charCodeAt(index-1),b=text.charCodeAt(index);
    return a>=0xd800&&a<=0xdbff&&b>=0xdc00&&b<=0xdfff;
  }
  function redact(text,ranges,marker='[REDACTED]'){
    validText(text);validText(marker,64);array(ranges,0,MAX_HINTS);if(!marker)fail('invalid-marker');
    for(const r of ranges)if(!r||!Number.isInteger(r.start)||!Number.isInteger(r.end))fail('invalid-range');
    const sorted=[...ranges].sort((a,b)=>a.start-b.start||a.end-b.end),out=[];
    let next=0;
    for(const r of sorted){
      if(!r||!Number.isInteger(r.start)||!Number.isInteger(r.end)||r.start<next||r.end<=r.start||
        r.end>text.length||splitSurrogate(text,r.start)||splitSurrogate(text,r.end))fail('invalid-range');
      out.push(text.slice(next,r.start),marker);next=r.end;
    }
    out.push(text.slice(next));return validText(out.join(''));
  }

  function mount(host,{language='ru',document:doc,text,onExport,onCancel=()=>{}}={}){
    if(!host?.ownerDocument||typeof onExport!=='function'||typeof onCancel!=='function'||
      (doc!==undefined)===(text!==undefined))fail('invalid-options');
    const en=language==='en',t=(ru,eng)=>en?eng:ru, d=host.ownerDocument;
    // Flatten now; no live reference to or mutation of the Office document.
    let base=doc===undefined?validText(normalized(validText(text))):flattenDocument(doc,{language});
    let plusAlt=doc===undefined?null:flattenDocument(doc,{includeImageAlt:true,language});
    if(plusAlt===base)plusAlt=null;
    doc=undefined;text=undefined;
    let live=true,pending=false,stale=false,valid=true,hints=[],limited=false,unchecked=[],selectors=[];
    let suggestedText='',reviewedText=null,lastSaved=null;
    const panel=d.createElement('section');panel.className='lr-clean-export';
    const el=(tag,parent,content)=>{const n=d.createElement(tag);if(content!==undefined)n.textContent=content;parent.append(n);return n;};
    const controls=[],labelled=(parent,copy,key)=>{const label=el('label',parent);const input=el('input',label);input.type='checkbox';input.dataset.cleanExport=key;el('span',label,copy);controls.push(input);return input;};
    const button=(parent,key,copy,handler)=>{const b=el('button',parent,copy);b.type='button';b.dataset.cleanExport=key;b.onclick=handler;controls.push(b);return b;};
    const heading=el('h2',panel,t('Чистый экспорт','Clean export'));heading.tabIndex=-1;
    el('p',panel,t('Автоматические подсказки могут ошибаться и пропускать данные. Проверьте весь текст. Изменяется только эта копия.','Heuristic suggestions can miss sensitive data or be wrong. Review all text. Only this copy changes.'));
    const alt=plusAlt===null?null:labelled(panel,t('Включить подписи изображений (заменит текущий черновик копией исходного текста)','Include image descriptions (replaces this draft with a copy of the original text)'),'include-alt');
    const bar=el('div',panel);bar.className='lr-clean-export__actions';
    const refreshButton=button(bar,'refresh',t('Обновить предложения','Refresh suggestions'),refresh);
    const apply=button(bar,'apply',t('Скрыть отмеченные','Redact checked'),()=>{
      if(output.value!==suggestedText){changed();return;}
      applyRanges(hints.filter((_,i)=>unchecked[i]?.checked));
    });
    const manual=button(bar,'manual',t('Скрыть выделение','Redact selection'),()=>{
      if(pending)return;
      let a=output.selectionStart,b=output.selectionEnd;
      if(a===b){setStatus(t('Выделите текст для скрытия.','Select text to redact.'));output.focus();return;}
      if(splitSurrogate(output.value,a))a--;if(splitSurrogate(output.value,b))b++;
      applyRanges([{start:a,end:b}]);
    });
    const reset=button(bar,'reset',t('Вернуть исходный текст','Reset to source text'),()=>{
      if(pending)return;const target=alt?.checked?plusAlt:base;
      if(output.value!==target&&output.value!==lastSaved&&!confirmReset())return;
      output.value=target;refresh();
    });
    const hintLabel=el('h3',panel,t('Предложения для проверки','Suggestions to review'));
    const hintArea=el('div',panel);hintArea.className='lr-clean-export__hints';hintArea.setAttribute('aria-label',hintLabel.textContent);
    const textLabel=el('label',panel,t('Редактируемый текст для экспорта','Editable export text'));
    const output=el('textarea',textLabel);output.dataset.cleanExport='text';output.rows=12;output.spellcheck=false;output.autocomplete='off';output.value=base;controls.push(output);
    const note=el('p',panel);note.dataset.cleanExport='count';
    const review=labelled(panel,t('Я проверил(а) текущий текст и понимаю, что предложения могут быть неполными.','I reviewed the current text and understand the suggestions may be incomplete.'),'review');
    const footer=el('div',panel);footer.className='lr-clean-export__actions';
    const exportBtn=button(footer,'export',t('Сохранить копию TXT…','Save TXT copy…'),save);
    const cancel=button(footer,'cancel',t('Отмена','Cancel'),()=>{if(live&&!pending)onCancel();});
    const status=el('output',panel);status.dataset.cleanExport='status';status.setAttribute('role','status');status.setAttribute('aria-live','polite');
    const categories={email:t('Электронная почта','Email'),phone:t('Телефон / число','Phone / number'),secret:t('Возможный секрет','Possible secret'),query:t('Параметр адреса','URL parameter')};
    const marker=t('[СКРЫТО]','[REDACTED]');
    function setStatus(s){if(live)status.textContent=s;}
    function confirmReset(){return d.defaultView.confirm(t('Вернуть исходный текст и отменить текущие правки копии?','Replace the edited copy with the original text?'));}
    const hasChecked=()=>unchecked.some(box=>box.checked);
    function state(){
      if(!live)return;
      for(const c of controls)c.disabled=pending;
      for(const c of [...unchecked,...selectors])c.disabled=pending||stale;
      refreshButton.disabled=pending||!valid;
      const marked=hasChecked();
      apply.disabled=pending||stale||!valid||!marked;
      manual.disabled=pending||!valid;
      review.disabled=pending||stale||!valid||marked;
      exportBtn.disabled=review.disabled||!review.checked||reviewedText!==output.value;
      reset.disabled=pending;cancel.disabled=pending;
    }
    function updateCount(){
      if(!valid){note.textContent=t('Текст превышает допустимый размер или содержит недопустимые символы.','Text is oversized or contains invalid characters.');return;}
      note.textContent=stale?t('Текст изменён. Обновите предложения перед проверкой.','Text changed. Refresh suggestions before review.'):
        t('Предложения: ','Suggestions: ')+hints.length+(limited?t(' (лимит списка, проверьте остальное вручную)',' (list limit; check the rest manually)'):'');
    }
    function refresh(){
      if(!live||pending)return;
      review.checked=false;reviewedText=null;hintArea.replaceChildren();unchecked=[];selectors=[];hints=[];limited=false;
      try{
        suggestedText=output.value;const result=suggest(suggestedText);hints=result.ranges;limited=result.limited;valid=true;stale=false;
        let rowNumber=1,pos=0;
        for(const [i,range] of hints.entries()){
          while(pos<range.start){if(suggestedText.charCodeAt(pos++)===10)rowNumber++;}
          const row=el('div',hintArea);row.className='lr-clean-export__hint';row.dataset.cleanKind=range.kinds.join(' ');
          // Mask the match in the list itself; the user may select it in the
          // local text preview. No raw sensitive value in status/labels.
          const label=el('label',row),box=el('input',label);box.type='checkbox';unchecked.push(box);
          el('span',label,range.kinds.map(k=>categories[k]).join(' / ')+' · '+t('стр. ','line ')+rowNumber+' · '+(range.end-range.start)+' '+t('симв.','chars'));
          box.onchange=()=>{
            review.checked=false;reviewedText=null;
            setStatus(hasChecked()?t('Отмеченный текст пока виден. Нажмите «Скрыть отмеченные» или снимите отметки.','Marked text is still visible. Choose “Redact checked” or uncheck the suggestions.'):
              t('Проверьте текущий текст перед сохранением.','Review the current text before saving.'));
            state();
          };
          const select=el('button',row,t('Выделить','Select'));select.type='button';selectors.push(select);select.onclick=()=>{
            if(!live||pending||stale)return;output.focus();output.setSelectionRange(range.start,range.end);
          };
          select.dataset.cleanSelect=String(i);
        }
        setStatus(t('Отметьте нужные предложения или отредактируйте текст вручную.','Check suggestions to redact or edit the text manually.'));
      }catch{
        valid=false;stale=true;
        setStatus(t('Неверный текст или превышен лимит размера.','Invalid text or size limit exceeded.'));
      }
      updateCount();state();
    }
    function applyRanges(ranges){
      if(!live||pending||!valid||!ranges.length)return;
      try{output.value=redact(output.value,ranges,marker);refresh();}
      catch{setStatus(t('Не удалось скрыть выделение: проверьте размер и границы.','Unable to redact selection: check size and boundaries.'));}
    }
    function changed(){
      if(!live||pending)return;
      review.checked=false;reviewedText=null;stale=true;
      try{validText(output.value);valid=true;setStatus(t('Текст изменён. Обновите предложения.','Text changed. Refresh suggestions.'));}
      catch{valid=false;setStatus(t('Неверный текст или превышен лимит размера.','Invalid text or size limit exceeded.'));}
      hintArea.replaceChildren();unchecked=[];selectors=[];hints=[];limited=false;
      updateCount();state();
    }
    async function save(){
      if(!live||pending||!valid||stale||hasChecked()||!review.checked)return;
      if(output.value!==suggestedText||output.value!==reviewedText){changed();return;}
      let snapshot;try{snapshot=validText(output.value);}catch{changed();return;}
      pending=true;state();setStatus(t('Ожидание сохранения локальной копии…','Waiting for local copy to save…'));
      try{
        const ok=await onExport(snapshot);
        if(live&&ok===true)lastSaved=snapshot;
        if(live)setStatus(ok===true?t('Текстовая копия сохранена.','Text copy saved.'):
          t('Копия не сохранена или сохранение отменено. Текст остался здесь.','Copy not saved or cancelled. Your text is still here.'));
      }catch{
        if(live)setStatus(t('Не удалось сохранить копию. Текст остался здесь.','Unable to save copy. Your text is still here.'));
      }finally{if(live){pending=false;state();}}
    }
    output.addEventListener('input',changed);review.onchange=()=>{
      if(output.value!==suggestedText){changed();return;}
      reviewedText=review.checked?output.value:null;state();
    };
    if(alt)alt.onchange=()=>{
      if(pending)return;
      const old=alt.checked?base:plusAlt;
      if(output.value!==old&&output.value!==lastSaved&&!confirmReset()){alt.checked=!alt.checked;return;}
      output.value=alt.checked?plusAlt:base;refresh();
    };
    host.append(panel);refresh();
    return {focusHeading(){if(live)heading.focus();},getText:()=>live?output.value:'',isDirty:()=>live&&output.value!==(lastSaved??(alt?.checked?plusAlt:base)),
      isPending:()=>live&&pending,destroy(){if(!live)return;live=false;output.value='';hintArea.replaceChildren();base='';plusAlt=null;lastSaved=reviewedText=null;suggestedText='';hints=[];unchecked=[];selectors=[];panel.remove();}};
  }
  window.LiteRustOfficeCleanExport=Object.freeze({flattenDocument,suggest,redact,mount});
})();
