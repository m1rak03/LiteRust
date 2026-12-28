/* LiteRust Office Center: a local, bounded, single-sheet editor. No remote data sources. */
(function (root, factory) {
  'use strict';
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.LiteRustOfficeSheets = api;
})(typeof window === 'object' ? window : globalThis, function () {
  'use strict';
  const LIMIT = Object.freeze({rows:128, cols:26, cell:2048, bytes:256*1024, csvBytes:768*1024,
    fileBytes:2*1024*1024, depth:64, tokens:512, steps:150000});
  const bytes = new TextEncoder();
  const numeral = /^-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?$/;
  const cellName = (r,c) => String.fromCharCode(65+c)+(r+1);
  const blank = () => ({kind:'text', value:''});
  const fail = code => {throw new Error(code)};
  function dimensions(n, max) {if (!Number.isInteger(n)||n<1||n>max) fail('bounds');return n}
  function validText(v) {if(typeof v!=='string'||v.length>LIMIT.cell||v.includes('\0'))fail('field');return v}
  function numericLiteral(value) {
    return numeral.test(value)&&Number.isFinite(Number(value))&&
      (!/^-?[0-9]+$/.test(value)||Number.isSafeInteger(Number(value)));
  }
  function typed(value, allowFormulas) {
    validText(value);
    if (allowFormulas === true && value.startsWith('=')) return {kind:'formula',value};
    if(numericLiteral(value))return {kind:'number',value};
    return {kind:'text',value};
  }
  function createSheet(rows=8,cols=5) {
    dimensions(rows,LIMIT.rows);dimensions(cols,LIMIT.cols);
    return {version:1,rows:Array.from({length:rows},()=>Array.from({length:cols},blank))};
  }
  function validateSheet(obj) {
    if (!obj||obj.version!==1||!Array.isArray(obj.rows)) fail('format');
    dimensions(obj.rows.length,LIMIT.rows);
    const cols=dimensions(obj.rows[0]?.length,LIMIT.cols);
    let total=0;
    const rows=[];
    for(const fields of obj.rows) {
      if(!Array.isArray(fields)||fields.length!==cols)fail('format');
      const row=[];
      for(const cell of fields) {
        if(!cell||!['text','number','formula'].includes(cell.kind))fail('format');
        const value=validText(cell.value);
        if(cell.kind==='formula'&&!value.startsWith('='))fail('format');
        if(cell.kind==='number'&&!numericLiteral(value))fail('format');
        total+=bytes.encode(value).length;if(total>LIMIT.bytes)fail('bounds');
        row.push({kind:cell.kind,value});
      }
      rows.push(row);
    }
    return {version:1,rows};
  }

  function validateEvidence(input){
    if(!input||typeof input!=='object')fail('evidence');
    const {text,url,date}=input;
    for(const field of [text,url,date]){
      validText(field);
      // Avoid replacing malformed UTF-16 with U+FFFD during later UTF-8 serialization.
      if(typeof field.isWellFormed==='function'&&!field.isWellFormed())fail('evidence');
    }
    if(!text.trim())fail('evidence');
    // URLs are inert literal source labels, not navigation or fetch commands.
    const authority=/^https?:\/\/([^/?#]+)/i.exec(url);
    if(!authority||authority[1].includes('@')||/[\s\\\p{Cc}\u202a-\u202e\u2066-\u2069]/u.test(url))fail('evidence');
    let parsed;try{parsed=new URL(url)}catch{fail('evidence')}
    if(!parsed.hostname||!['http:','https:'].includes(parsed.protocol)||parsed.username||parsed.password)fail('evidence');
    // Accept an ISO calendar date or UTC capture timestamp. Reject rollover dates/times rather than normalize.
    const calendar=/^\d{4}-\d{2}-\d{2}$/.test(date);
    if(!calendar&&!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,3})?Z$/.test(date))fail('evidence');
    const parsedDate=new Date(date);
    if(!Number.isFinite(parsedDate.getTime())||parsedDate.toISOString().slice(0,calendar?10:19)!==date.slice(0,calendar?10:19))fail('evidence');
    return {text,url,date};
  }
  function appendEvidence(sheet,input){
    const next=validateSheet(sheet),evidence=validateEvidence(input);
    if(next.rows.length>=LIMIT.rows)fail('bounds');
    const cols=Math.max(3,next.rows[0].length);
    for(const row of next.rows)while(row.length<cols)row.push(blank());
    const row=[evidence.text,evidence.url,evidence.date].map(value=>({kind:'text',value}));
    while(row.length<cols)row.push(blank());
    next.rows.push(row);
    return validateSheet(next);
  }
  // Preview keeps only the validated literal capture and never touches the sheet itself.
  // The host must append to the CURRENT sheet in its explicit, synchronous Add callback.
  function mountEvidencePreview(container,{language='ru',evidence:input,onAdd,onCancel}={}){
    const evidence=Object.freeze(validateEvidence(input));
    if(typeof onAdd!=='function')fail('evidence');
    const d=container.ownerDocument,ru=language!=='en',t=ru?{
      title:'Добавление фрагмента',tip:'Добавить строку в конец текущей таблицы. Столбцы A, B, C: цитата, источник, дата. Все значения сохраняются как текст.',
      text:'A · Цитата',url:'B · URL источника',date:'C · Дата (UTC)',add:'Добавить в таблицу',cancel:'Отмена',
      failed:'Не удалось добавить строку. Проверьте размер таблицы или завершите текущую правку.'
    }:{
      title:'Add selected fragment',tip:'Append a row to the current sheet. Columns A, B, C: quote, source, date. All values are stored as text.',
      text:'A · Quote',url:'B · Source URL',date:'C · Date (UTC)',add:'Add to sheet',cancel:'Cancel',
      failed:'Could not add the row. Check the sheet limits or finish the current edit.'
    };
    function el(tag,parent,value){
      const node=d.createElement(tag);if(value!==undefined)node.textContent=value;parent.appendChild(node);return node;
    }
    const panel=el('section',container);panel.className='lr-office-sheet';panel.dataset.evidencePreview='';
    panel.setAttribute('aria-label',t.title);panel.style.minWidth='0';panel.style.maxWidth='100%';
    el('h2',panel,t.title);el('p',panel,t.tip).className='sheet-tip';
    const fields=el('dl',panel);fields.style.margin='0';
    for(const key of ['text','url','date']){
      const term=el('dt',fields,t[key]);term.style.fontWeight='600';
      const value=el('dd',fields,evidence[key]);value.dataset.evidenceField=key;
      // textContent and pre-wrap preserve the exact quote in a safely rendered local card.
      value.style.margin='.2rem 0 .75rem';value.style.whiteSpace='pre-wrap';value.style.overflowWrap='anywhere';
    }
    const actions=el('div',panel);actions.className='sheet-actions';const add=el('button',actions,t.add),cancel=el('button',actions,t.cancel);
    add.type=cancel.type='button';add.dataset.action='add-evidence';cancel.dataset.action='cancel-evidence';
    const status=el('p',panel,'');status.className='sheet-status';status.setAttribute('role','status');status.setAttribute('aria-live','polite');
    let live=true,busy=false;
    function destroy(){if(live){live=false;panel.remove()}}
    add.addEventListener('click',()=>{
      if(!live||busy)return;busy=true;
      try{if(onAdd(evidence)===true){destroy();return}}
      catch{/* Report refusal without exposing untrusted input or a stack trace. */}
      finally{busy=false}
      status.textContent=t.failed;
    });
    cancel.addEventListener('click',()=>{if(!live||busy)return;destroy();if(typeof onCancel==='function')onCancel()});
    return Object.freeze({destroy});
  }

  // Strict CSV with comma delimiter and quoted fields; LF and CR are also accepted.
  // Formula parsing is never implied by CSV syntax; the caller must opt in.
  function importCSV(input,{allowFormulas=false}={}) {
    if(typeof input!=='string'||input.length>LIMIT.csvBytes||bytes.encode(input).length>LIMIT.csvBytes)fail('bounds');
    const source=input.replace(/^\uFEFF/,'');
    let row=[],rows=[],field='',quoted=false,closed=false,endedRow=false,maxCols=1;
    function endField(){if(row.length>=LIMIT.cols)fail('bounds');row.push(typed(field,allowFormulas));field='';closed=false;}
    function endRow(){endField();if(rows.length>=LIMIT.rows)fail('bounds');maxCols=Math.max(maxCols,row.length);rows.push(row);row=[];}
    for(let i=0;i<source.length;i++) {
      const ch=source[i];endedRow=false;
      if(quoted) {
        if(ch==='"'){if(source[i+1]==='"'){field+='"';i++}else{quoted=false;closed=true}}
        else field+=ch;
      } else if(ch===',') endField();
      else if(ch==='\r'||ch==='\n') {if(ch==='\r'&&source[i+1]==='\n')i++;endRow();endedRow=true}
      else if(ch==='"'&&!field&&!closed)quoted=true;
      else if(closed||ch==='"')fail('csv');
      else field+=ch;
      if(field.length>LIMIT.cell)fail('field');
    }
    if(quoted)fail('csv');
    if(!endedRow)endRow();
    for(const row of rows)while(row.length<maxCols)row.push(blank());
    return validateSheet({version:1,rows});
  }

  class CalcError extends Error {}
  function err(code){throw new CalcError(code)}
  function ref(token) {
    const m=/^([A-Z]+)([1-9][0-9]*)$/.exec(token);
    if(!m)err('#FORMULA!');
    if(m[1].length!==1||m[2].length>3)err('#REF!');
    return [Number(m[2])-1,m[1].charCodeAt(0)-65];
  }
  function finite(n){if(!Number.isFinite(n))err('#NUM!');return n}
  function scalar(v){if(v==='')return 0;if(typeof v!=='number')err('#VALUE!');return v}
  function formulaValue(source,read,height,width,step) {
    // Tokens, expression nesting, cross-cell recursion and workbook evaluation all have bounds.
    const lex=/\s*(?:(\d+(?:\.\d*)?(?:[eE][+-]?\d+)?|\.\d+(?:[eE][+-]?\d+)?)|([A-Za-z]+[0-9]*)|([+*/():,\-]))/y;
    const s=source.slice(1).trim(),tokens=[];
    let offset=0;
    while(offset<s.length){
      lex.lastIndex=offset;const m=lex.exec(s);if(!m)err('#FORMULA!');
      if(tokens.length>=LIMIT.tokens)err('#LIMIT!');
      tokens.push(m[1]?{kind:'num',value:finite(Number(m[1]))}:m[2]?{kind:'id',value:m[2].toUpperCase()}:{kind:m[3]});
      offset=lex.lastIndex;
    }
    let pos=0;
    const peek=(n=0)=>tokens[pos+n]||{kind:'end'};
    const take=kind=>{if(peek().kind===kind){pos++;return true}return false};
    const need=kind=>{if(!take(kind))err('#FORMULA!')};
    function loc(token){const [r,c]=ref(token);if(r>=height||c>=width)err('#REF!');return [r,c]}
    function func(name,d) {
      if(name!=='SUM'&&name!=='AVERAGE')err('#NAME?');
      let sum=0,count=0;
      function accumulate(v){if(typeof v==='number'){sum=finite(sum+v);count++}}
      if(!take(')')) {
        do {
          if(peek().kind==='id'&&peek(1).kind===':'&&peek(2).kind==='id'){
            const [r1,c1]=loc(peek().value),[r2,c2]=loc(peek(2).value);pos+=3;
            for(let r=Math.min(r1,r2);r<=Math.max(r1,r2);r++)
              for(let c=Math.min(c1,c2);c<=Math.max(c1,c2);c++){step();accumulate(read(r,c))}
          }else accumulate(expr(d+1));
        }while(take(','));
        need(')');
      }
      if(name==='SUM')return sum;if(!count)err('#DIV/0!');return finite(sum/count);
    }
    function atom(d) {
      if(d>LIMIT.depth)err('#LIMIT!');step();
      if(take('+'))return scalar(atom(d+1));
      if(take('-'))return finite(-scalar(atom(d+1)));
      if(take('(')){const v=expr(d+1);need(')');return v}
      const t=peek();if(take('num'))return t.value;
      if(take('id')){
        if(take('('))return func(t.value,d);
        const [r,c]=loc(t.value);return read(r,c);
      }
      err('#FORMULA!');
    }
    function term(d){let a=atom(d);while(peek().kind==='*'||peek().kind==='/'){
      const op=tokens[pos++].kind,b=scalar(atom(d));a=scalar(a);if(op==='/'&&b===0)err('#DIV/0!');a=finite(op==='*'?a*b:a/b);
    }return a}
    function expr(d){let a=term(d);while(peek().kind==='+'||peek().kind==='-'){
      const op=tokens[pos++].kind,b=scalar(term(d));a=finite(scalar(a)+(op==='+'?b:-b));
    }return a}
    const result=expr(0);if(peek().kind!=='end')err('#FORMULA!');return result;
  }
  function calculate(input) {
    const {rows}=validateSheet(input),height=rows.length,width=rows[0].length;
    const cache=new Map(),active=new Set();let steps=0;
    function step(){if(++steps>LIMIT.steps)err('#LIMIT!')}
    function read(r,c) {
      const cell=rows[r][c],key=r*width+c;
      if(cell.kind==='text')return cell.value;
      if(cell.kind==='number')return Number(cell.value);
      if(cache.has(key)){const v=cache.get(key);if(v instanceof CalcError)throw v;return v}
      if(active.has(key))err('#CYCLE!');if(active.size>=LIMIT.depth)err('#LIMIT!');
      active.add(key);
      try{const v=formulaValue(cell.value,read,height,width,step);cache.set(key,v);return v}
      catch(e){if(e instanceof CalcError&&e.message!=='#LIMIT!')cache.set(key,e);throw e}
      finally{active.delete(key)}
    }
    return rows.map((row,r)=>row.map((_,c)=>{try{return read(r,c)}catch(e){if(e instanceof CalcError)return e.message;throw e}}));
  }
  function exportCSV(input) {
    const sheet=validateSheet(input),values=calculate(sheet);let neutralized=0,total=0;
    const rows=sheet.rows.map((row,r)=>row.map((cell,c)=>{
      const v=cell.kind==='formula'?values[r][c]:cell.kind==='number'?Number(cell.value):cell.value;
      let s=cell.kind==='number'?cell.value:String(v);
      // Quotes alone do not neutralize formula interpretation in spreadsheet applications.
      if(typeof v==='string'&&/^(?:[\t\r\n]|[\s\uFEFF]*[=+@＝＋－＠-])/u.test(s)){s="'"+s;neutralized++}
      const field=/[",\r\n]/.test(s)?'"'+s.replace(/"/g,'""')+'"':s;
      total+=bytes.encode(field).length+(c>0?1:0)+(r>0&&c===0?2:0);
      if(total>LIMIT.csvBytes)fail('bounds');
      return field;
    }).join(','));
    return {text:rows.join('\r\n'),neutralized};
  }

  const strings={
    ru:{title:'Таблица',tip:'Стрелки перемещают по ячейкам. F2 или Enter открывает редактор. Enter применяет, Shift+Enter вставляет новую строку, Esc отменяет.',
      field:'Ячейка',type:'Тип',auto:'Авто',text:'Текст',formula:'Формула',apply:'Применить',cancel:'Отменить',row:'+ строка',col:'+ столбец',
      save:'Скачать таблицу',saveHost:'Сохранить таблицу',open:'Открыть таблицу или CSV (заменит текущую)',exchange:'Обмен CSV',csv:'Текст CSV с запятыми',
      warning:'Импорт по умолчанию читает формулы как текст. Экспорт CSV сохраняет результаты вычислений, а перед потенциально исполняемым текстом добавляет апостроф. Для точного восстановления формул скачайте таблицу.',
      enable:'Вычислять поддерживаемые формулы при следующем импорте CSV',import:'Заменить таблицу из CSV',export:'Показать CSV',download:'Скачать CSV',
      protected:'Защищённых текстовых значений: ',read:'Таблица открыта.',imported:'CSV загружен.',requested:'Файл передан браузеру для скачивания.',
      invalid:'Не удалось прочитать данные: проверьте формат, размер и пределы таблицы. Текущие данные сохранены.',
      changed:'Данные изменились во время чтения. Откройте файл ещё раз.',limit:'Достигнут предел размера таблицы.',applied:'Изменения применены.',discard:'Заменить таблицу и потерять несохранённые изменения?',cancelled:'Таблица не заменена.',
      dirty:'Есть несохранённые изменения',clean:'Нет несохранённых изменений',saving:'Ожидаем подтверждения сохранения.',saved:'Таблица сохранена.',
      failedSave:'Сохранение не подтверждено; изменения сохранены в редакторе.',olderSaved:'Сохранён предыдущий снимок. Новые изменения остаются в редакторе.'},
    en:{title:'Spreadsheet',tip:'Use arrow keys to navigate. F2 or Enter opens the editor. Enter applies, Shift+Enter inserts a line break, Esc cancels.',
      field:'Cell',type:'Type',auto:'Auto',text:'Text',formula:'Formula',apply:'Apply',cancel:'Cancel',row:'+ row',col:'+ column',
      save:'Download sheet',saveHost:'Save sheet',open:'Open sheet or CSV (replaces this sheet)',exchange:'CSV exchange',csv:'Comma-delimited CSV',
      warning:'Imports read formulas as text by default. CSV export stores calculated results and adds an apostrophe before potentially executable text. Download a sheet to retain formulas exactly.',
      enable:'Evaluate supported formulas on the next CSV import',import:'Replace sheet from CSV',export:'Show CSV',download:'Download CSV',
      protected:'Protected text values: ',read:'Sheet opened.',imported:'CSV loaded.',requested:'Sent file to the browser for download.',
      invalid:'Could not read data: check the format, size and sheet limits. Existing data kept.',
      changed:'Data changed while reading. Open the file again.',limit:'Sheet size limit reached.',applied:'Changes applied.',discard:'Replace the sheet and discard its unsaved changes?',cancelled:'Did not replace the sheet.',
      dirty:'Unsaved changes',clean:'No unsaved changes',saving:'Waiting for save confirmation.',saved:'Sheet saved.',
      failedSave:'Save not confirmed; changes kept in the editor.',olderSaved:'Previous snapshot saved. Newer changes remain in the editor.'}
  };
  function mount(container,{language='ru',sheet:initial,onChange,onDirtyChange,onSave}={}) {
    const d=container.ownerDocument,w=d.defaultView,t=language==='en'?strings.en:strings.ru;
    let model=initial===undefined?createSheet():validateSheet(initial), r=0,c=0,
      live=true, generation=0, loadId=0, editorChanged=false, appliedDirty=false, notifiedDirty=null, pending=null;
    function el(tag,parent,content,cls) {
      const e=d.createElement(tag);if(content!==undefined)e.textContent=content;
      if(cls)e.className=cls;parent.appendChild(e);return e;
    }
    const panel=el('section',container,undefined,'lr-office-sheet');panel.setAttribute('aria-label',t.title);
    el('h2',panel,t.title);el('p',panel,t.tip,'sheet-tip');
    function button(parent,action,label,fn) {
      const b=el('button',parent,label);b.type='button';b.dataset.action=action;b.addEventListener('click',fn);return b;
    }
    function field(parent,tag,label,action) {
      const l=el('label',parent,label),e=el(tag,l);e.dataset.action=action;
      return [l,e];
    }
    const bar=el('div',panel,undefined,'sheet-actions');
    const saveButton=button(bar,'save-file',typeof onSave==='function'?t.saveHost:t.save,requestSave);
    const dirtyLabel=el('span',bar,'','sheet-dirty');dirtyLabel.dataset.action='dirty-state';dirtyLabel.setAttribute('aria-live','polite');
    const [,open]=field(bar,'input',t.open,'open-file');open.type='file';open.accept='.json,.csv,text/csv,application/json';
    const editArea=el('div',panel,undefined,'sheet-edit');
    const [editLabel,edit]=field(editArea,'textarea','', 'edit');edit.rows=2;edit.maxLength=LIMIT.cell;
    const [,kind]=field(editArea,'select',t.type,'kind');
    for(const key of ['auto','text','formula']){const o=el('option',kind,t[key]);o.value=key}
    button(editArea,'apply',t.apply,()=>{if(apply()){focusCell();message(t.applied)}});
    button(editArea,'cancel',t.cancel,()=>{cancelDraft();focusCell()});
    const scroll=el('div',panel,undefined,'sheet-scroll');
    const size=el('div',panel,undefined,'sheet-actions');
    const addRow=button(size,'add-row',t.row,()=>resize(true)), addCol=button(size,'add-col',t.col,()=>resize(false));
    const exchange=el('details',panel);el('summary',exchange,t.exchange);exchange.open=true;
    el('p',exchange,t.warning,'sheet-tip');
    const [,csv]=field(exchange,'textarea',t.csv,'csv-text');csv.rows=3;csv.maxLength=LIMIT.csvBytes;
    const opt=el('label',exchange),allow=el('input',opt);allow.type='checkbox';allow.dataset.action='allow-formulas';opt.appendChild(d.createTextNode(t.enable));
    const csvBar=el('div',exchange,undefined,'sheet-actions');
    button(csvBar,'import-text',t.import,()=>{const formulas=allow.checked;allow.checked=false;try{const next=importCSV(csv.value,{allowFormulas:formulas});if(confirmReplace()){replace(next,true);message(t.imported)}}catch{message(t.invalid)}});
    button(csvBar,'export-text',t.export,()=>csvOut(false));button(csvBar,'download-csv',t.download,()=>csvOut(true));
    const status=el('output',panel,'','sheet-status');status.dataset.action='status';status.setAttribute('aria-live','polite');
    function message(s){status.textContent=s}
    function isDirty(){return appliedDirty||editorChanged}
    function notifyDirty(){
      const next=isDirty();dirtyLabel.textContent=next?t.dirty:t.clean;
      if(next!==notifiedDirty){notifiedDirty=next;if(typeof onDirtyChange==='function')onDirtyChange(next)}
    }
    function draftChanged(){editorChanged=true;generation++;notifyDirty()}
    function cancelDraft(){if(editorChanged)generation++;updateEditor();notifyDirty()}
    function changed(){generation++;appliedDirty=true;notifyDirty();if(typeof onChange==='function')onChange(validateSheet(model))}
    function confirmReplace(){
      if(!isDirty()||w.confirm(t.discard))return true;
      message(t.cancelled);return false;
    }
    function replace(next,imported=false){
      // Validate before touching either the current model or any pending editor draft.
      const clean=validateSheet(next);model=clean;r=0;c=0;generation++;editorChanged=false;appliedDirty=imported;
      draw(false);notifyDirty();if(imported&&typeof onChange==='function')onChange(validateSheet(model));
    }
    function finishSave(request,success){
      if(!live||pending!==request)return false;
      pending=null;saveButton.disabled=false;
      if(success!==true){message(t.failedSave);return false}
      if(generation!==request.generation||editorChanged||JSON.stringify(model)!==request.key){
        message(t.olderSaved);return false;
      }
      appliedDirty=false;notifyDirty();message(t.saved);return true;
    }
    function requestSave(){
      if(!live||pending||!apply())return;
      if(typeof onSave!=='function'){
        download('LiteRust.lrsheet.json','application/json',JSON.stringify(model));message(t.requested);return;
      }
      const snapshot=validateSheet(model);
      for(const row of snapshot.rows){for(const cell of row)Object.freeze(cell);Object.freeze(row)}
      Object.freeze(snapshot.rows);Object.freeze(snapshot);
      const request={snapshot,generation,key:JSON.stringify(snapshot)};
      pending=request;saveButton.disabled=true;message(t.saving);
      const ack=success=>finishSave(request,success);
      try{
        const result=onSave(snapshot,ack);
        if(result===false)ack(false); // Host declined dispatch; no native reply will follow.
        else if(result&&typeof result.then==='function')Promise.resolve(result).catch(()=>ack(false));
      }catch{ack(false)}
    }
    function download(name,mime,data){
      const url=w.URL.createObjectURL(new w.Blob([data],{type:mime+';charset=utf-8'}));
      try{const a=d.createElement('a');a.href=url;a.download=name;panel.appendChild(a);try{a.click()}finally{a.remove()}}
      finally{w.setTimeout(()=>w.URL.revokeObjectURL(url),1000)}
    }
    function csvOut(file){
      if(!apply())return;
      let result;try{result=exportCSV(model)}catch{message(t.limit);return}
      if(file)download('LiteRust.csv','text/csv',result.text);
      else csv.value=result.text;
      message((file?t.requested+' ':'')+t.protected+result.neutralized);
    }
    open.addEventListener('change',async()=>{
      const file=open.files?.[0],ticket=++loadId,at=generation;open.value='';if(!file)return;
      const isCsv=/\.csv$/i.test(file.name),formulas=isCsv&&allow.checked;if(isCsv)allow.checked=false;
      try{
        if(file.size>(isCsv?LIMIT.csvBytes:LIMIT.fileBytes))fail('bounds');
        const value=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer());
        if(!live||ticket!==loadId)return;if(at!==generation){message(t.changed);return}
        const next=isCsv?importCSV(value,{allowFormulas:formulas}):validateSheet(JSON.parse(value));
        if(confirmReplace()){replace(next,true);message(isCsv?t.imported:t.read)}
      }catch{if(live&&ticket===loadId)message(t.invalid)}
    });
    function selected(){return scroll.querySelector('[data-cell="'+cellName(r,c)+'"]')}
    function focusCell(){selected()?.focus()}
    function updateEditor(){
      editorChanged=false;const cell=model.rows[r][c],label=t.field+' '+cellName(r,c);
      // Explicit type picker lets literal '=…' remain literal on a plain Enter.
      kind.value=cell.kind==='formula'?'formula':cell.kind==='text'&&typed(cell.value,true).kind!=='text'?'text':'auto';
      if(!editLabel.firstChild||editLabel.firstChild===edit)editLabel.insertBefore(d.createTextNode(label),edit);
      else editLabel.firstChild.nodeValue=label;
      edit.value=cell.value;
    }
    function apply(){
      if(!editorChanged)return true;
      try{
        const value=edit.value,entry=kind.value==='text'?{kind:'text',value}:typed(value,true);
        if(kind.value==='formula'&&entry.kind!=='formula')fail('format');
        const rows=model.rows.slice();rows[r]=rows[r].slice();rows[r][c]=entry;
        model=validateSheet({version:1,rows});editorChanged=false;changed();draw(false);return true;
      }catch{message(t.invalid);return false}
    }
    function startEdit(initial){
      edit.focus();if(initial!==undefined){edit.value=initial;kind.value='auto';draftChanged()}
      else edit.select();
    }
    edit.addEventListener('input',draftChanged);
    kind.addEventListener('change',draftChanged);
    edit.addEventListener('keydown',e=>{
      if(e.isComposing)return;
      if(e.key==='Enter'&&!e.shiftKey){e.preventDefault();if(apply())focusCell()}
      if(e.key==='Escape'){e.preventDefault();cancelDraft();focusCell()}
    });
    function move(nr,nc,focus=true) {
      const prev=selected();if(!apply()){edit.focus();return false}
      prev?.setAttribute('tabindex','-1');
      // apply() may rebuild the table.
      selected()?.setAttribute('tabindex','-1');
      r=Math.min(model.rows.length-1,Math.max(0,nr));c=Math.min(model.rows[0].length-1,Math.max(0,nc));
      selected()?.setAttribute('tabindex','0');updateEditor();if(focus)focusCell();return true;
    }
    function resize(addR){
      if(!apply())return;
      const rows=model.rows.map(row=>row.slice());
      if(addR&&rows.length<LIMIT.rows)rows.push(Array.from({length:rows[0].length},blank));
      else if(!addR&&rows[0].length<LIMIT.cols)for(const row of rows)row.push(blank());
      else {message(t.limit);return}
      model=validateSheet({version:1,rows});changed();draw(false);
    }
    function draw(focus) {
      const values=calculate(model),table=d.createElement('table');table.setAttribute('aria-label',t.title);
      const hr=el('tr',el('thead',table));el('th',hr,'');
      for(let j=0;j<values[0].length;j++)el('th',hr,String.fromCharCode(65+j)).scope='col';
      const tbody=el('tbody',table);
      for(let i=0;i<values.length;i++){
        const tr=el('tr',tbody);el('th',tr,String(i+1)).scope='row';
        for(let j=0;j<values[i].length;j++){
          const label=cellName(i,j),b=el('button',el('td',tr),String(values[i][j]));
          b.type='button';b.dataset.cell=label;b.dataset.r=i;b.dataset.c=j;
          b.tabIndex=i===r&&j===c?0:-1;b.setAttribute('aria-label',label+': '+String(values[i][j]));
        }
      }
      scroll.replaceChildren(table);addRow.disabled=values.length>=LIMIT.rows;addCol.disabled=values[0].length>=LIMIT.cols;
      updateEditor();if(focus)focusCell();
    }
    function fromEvent(e){
      const b=e.target.closest('button[data-cell]');if(!b||!scroll.contains(b))return null;
      return [Number(b.dataset.r),Number(b.dataset.c)];
    }
    scroll.addEventListener('click',e=>{const p=fromEvent(e);if(p)move(...p)});
    scroll.addEventListener('dblclick',e=>{if(fromEvent(e))startEdit()});
    scroll.addEventListener('keydown',e=>{
      const origin=fromEvent(e);if(e.isComposing||!origin||e.altKey||e.metaKey||e.ctrlKey)return;
      if((origin[0]!==r||origin[1]!==c)&&!move(origin[0],origin[1],false)){e.preventDefault();return}
      const delta={ArrowLeft:[0,-1],ArrowRight:[0,1],ArrowUp:[-1,0],ArrowDown:[1,0]};
      if(Object.hasOwn(delta,e.key)){e.preventDefault();move(r+delta[e.key][0],c+delta[e.key][1]);return}
      if(e.key==='Home'||e.key==='End'){e.preventDefault();move(r,e.key==='Home'?0:model.rows[0].length-1);return}
      if(e.key==='F2'||e.key==='Enter'){e.preventDefault();startEdit();return}
      if(e.key.length===1){e.preventDefault();if(!apply()){edit.focus();return}startEdit(e.key)}
    });
    draw(false);notifyDirty();
    return Object.freeze({
      getSheet(){if(!live)fail('closed');if(!apply())fail('format');return validateSheet(model)},
      // An explicit host import is a new unsaved sheet; an ordinary host load establishes a clean baseline.
      setSheet(next,{force=false,unsaved=false}={}){if(!live)fail('closed');const clean=validateSheet(next);if(isDirty()&&force!==true)return false;replace(clean,unsaved===true);return true},
      isDirty(){return live&&isDirty()},
      markSaved(snapshot){return pending&&pending.snapshot===snapshot?finishSave(pending,true):false},
      destroy(){if(!live)return;live=false;loadId++;pending=null;panel.remove()}
    });
  }

  return Object.freeze({LIMIT,createSheet,validateSheet,calculate,importCSV,exportCSV,appendEvidence,mountEvidencePreview,mount});
});
