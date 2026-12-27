/* Local editor component. No storage, navigation, printing or external resources.
 * Mount in a trusted service UI. onSave(snapshot, ack) must acknowledge the actual
 * native write (or return a boolean / Promise<boolean>); onPreview gets a copy.
 * Host owns New/Open, confirms discard and passes {force:true} only after consent.
 */
(() => {
  'use strict';
  const EMPTY = () => ({title:'', blocks:[{kind:'paragraph', runs:[]}]});
  const kinds = new Set(['paragraph','heading1','heading2','bullet','number']);
  const marks = ['bold','italic','underline'];
  const encode = new TextEncoder();
  const maxBytes = 512 * 1024;
  const copy = d => JSON.parse(JSON.stringify(d));
  const validText = t => typeof t === 'string' && !/[\u0000\ud800-\udfff]/u.test(t);
  const record = v => v !== null && typeof v === 'object' && !Array.isArray(v);
  const keys = (obj,allowed) => Object.keys(obj).every(k => allowed.includes(k));
  function valid(d) {
    if (!record(d) || !keys(d,['title','blocks']) || !validText(d.title) ||
        d.title.length>512 || encode.encode(d.title).length>512 || !Array.isArray(d.blocks) ||
        d.blocks.length<1 || d.blocks.length>2048) return false;
    let count=0, length=d.title.length;
    for (const b of d.blocks) {
      if (!record(b) || !keys(b,['kind','runs']) || !kinds.has(b.kind) || !Array.isArray(b.runs) ||
          (count+=b.runs.length)>4096) return false;
      for (const r of b.runs) {
        if (!record(r) || !keys(r,['text',...marks]) || !validText(r.text) ||
            (length+=r.text.length)>maxBytes ||
            !marks.every(k => !(k in r) || typeof r[k]==='boolean')) return false;
      }
    }
    return encode.encode(JSON.stringify(d)).length<=maxBytes;
  }
  const strings = {
    ru:{region:'Редактор документа',title:'Название документа',body:'Текст документа',style:'Стиль абзаца',
      paragraph:'Обычный текст',heading1:'Заголовок 1',heading2:'Заголовок 2',bullet:'Маркированный список',number:'Нумерованный список',
      bold:'Полужирный',italic:'Курсив',underline:'Подчёркивание',undo:'Отменить',redo:'Повторить',save:'Сохранить',preview:'Предпросмотр',
      clean:'Нет несохранённых изменений',dirty:'Есть несохранённые изменения',saving:'Сохранение…',error:'Не удалось сохранить. Черновик остался в редакторе.',
      invalid:'Документ имеет неподдерживаемый формат или превышает допустимый размер.',limit:'Изменение не применено: превышен размер документа или введён недопустимый символ.'},
    en:{region:'Document editor',title:'Document title',body:'Document body',style:'Paragraph style',
      paragraph:'Normal text',heading1:'Heading 1',heading2:'Heading 2',bullet:'Bulleted list',number:'Numbered list',
      bold:'Bold',italic:'Italic',underline:'Underline',undo:'Undo',redo:'Redo',save:'Save',preview:'Preview',
      clean:'No unsaved changes',dirty:'Unsaved changes',saving:'Saving…',error:'Could not save. Your draft is still in the editor.',
      invalid:'Unsupported document or size limit exceeded.',limit:'Edit not applied: document limit exceeded or invalid character.'}
  };

  // Chromium's editing surface may contain DIV or P paragraphs, semantic emphasis,
  // inline CSS emphasis, or nested list markup. Only text and the v1 enums survive.
  function readBlocks(body) {
    const out=[];
    const inherit=(el,incoming)=>{
      const s=el.style, tag=el.tagName;
      return {bold:s.fontWeight ? (s.fontWeight==='bold'||Number(s.fontWeight)>=600) : (incoming.bold||tag==='B'||tag==='STRONG'),
        italic:s.fontStyle ? s.fontStyle==='italic' : (incoming.italic||tag==='I'||tag==='EM'),
        underline:incoming.underline||tag==='U'||s.textDecorationLine.includes('underline')};
    };
    function flow(parent,kind,incoming,allowEmpty) {
      let runs=[],inline=false,any=false;
      const flush=force=>{
        if(inline||force){out.push({kind,runs});runs=[];inline=false;any=true;}
      };
      const add=(text,m)=>{
        if(!text)return;
        inline=true;
        const prev=runs[runs.length-1];
        if(prev&&marks.every(k=>!!prev[k]===!!m[k])){prev.text+=text;return;}
        const r={text};for(const k of marks)if(m[k])r[k]=true;runs.push(r);
      };
      const visit=(n,m)=>{
        if(n.nodeType===3){add(n.data,m);return;}
        if(n.nodeType!==1)return;
        const tag=n.tagName;
        if(tag==='BR'){
          // A final BR is the editable caret placeholder, not an extra line break.
          if(n.nextSibling)add('\n',m); else inline=true;
          return;
        }
        if(tag==='UL'||tag==='OL'){
          flush(false);flow(n,tag==='UL'?'bullet':'number',m,false);any=true;return;
        }
        if(['P','DIV','H1','H2','LI'].includes(tag)){
          flush(false);flow(n,tag==='H1'?'heading1':tag==='H2'?'heading2':tag==='LI'?kind:'paragraph',inherit(n,m),true);any=true;return;
        }
        const next=inherit(n,m);for(const child of n.childNodes)visit(child,next);
      };
      for(const child of parent.childNodes)visit(child,incoming);
      flush(allowEmpty&&!any&&!inline);
    }
    flow(body,'paragraph',{},true);return out;
  }
  function writeBlocks(owner,body,blocks) {
    const fragment=owner.createDocumentFragment();
    let list=null,lastKind=null;
    for(const b of blocks) {
      const isList=b.kind==='bullet'||b.kind==='number';
      if(isList&&(!list||lastKind!==b.kind)){list=owner.createElement(b.kind==='bullet'?'ul':'ol');fragment.append(list);}
      if(!isList)list=null;
      const p=owner.createElement(isList?'li':b.kind==='heading1'?'h1':b.kind==='heading2'?'h2':'p');
      for(const r of b.runs){
        if(!r.text)continue;
        let node=owner.createTextNode(r.text);
        for(const [m,tag] of [['underline','u'],['italic','em'],['bold','strong']])if(r[m]){
          const wrapper=owner.createElement(tag);wrapper.append(node);node=wrapper;
        }
        p.append(node);
      }
      if(!p.firstChild)p.append(owner.createElement('br'));
      (list||fragment).append(p);lastKind=b.kind;
    }
    body.replaceChildren(fragment);
  }

  function mount(container,options={}) {
    const owner=container.ownerDocument,w=owner.defaultView;
    const t=String(options.language||'ru').toLowerCase().startsWith('en')?strings.en:strings.ru;
    const controller=new w.AbortController(),on=(node,type,fn)=>node.addEventListener(type,fn,{signal:controller.signal});
    const el=(tag,cls,text)=>{
      const node=owner.createElement(tag);
      if(cls)node.className='office-editor__'+cls;
      if(text!==undefined)node.textContent=text;
      return node;
    };
    const root=el('section');root.className='office-editor';root.setAttribute('aria-label',t.region);root.lang=t===strings.en?'en':'ru';
    const titleLabel=el('label','title-label',t.title),title=el('textarea','title');
    title.rows=1;title.autocomplete='off';title.spellcheck=true;titleLabel.append(title);
    const bar=el('div','format'),style=el('select','style');
    style.setAttribute('aria-label',t.style);
    for(const k of kinds){const o=el('option',null,t[k]);o.value=k;style.append(o);}
    bar.append(style);
    const buttons={};
    const button=(name,caption,parent)=>{
      const b=el('button',name,caption);b.type='button';b.setAttribute('aria-label',t[name]);b.title=t[name];
      b.dataset.officeAction=name;parent.append(b);buttons[name]=b;return b;
    };
    for(const [name,label] of [['bold','B'],['italic','I'],['underline','U']]){
      const b=button(name,label,bar);b.setAttribute('aria-pressed','false');
    }
    button('undo','↶',bar);button('redo','↷',bar);
    const sheet=el('div','sheet'),body=el('div','body');sheet.append(body);
    body.contentEditable='true';body.setAttribute('role','textbox');body.setAttribute('aria-multiline','true');
    body.setAttribute('aria-label',t.body);body.spellcheck=true;
    const footer=el('div','footer'),status=el('span','status');status.setAttribute('role','status');footer.append(status);
    button('preview',t.preview,footer);button('save',t.save,footer);
    buttons.preview.disabled=typeof options.onPreview!=='function';
    root.append(titleLabel,bar,sheet,footer);container.append(root);

    let model=EMPTY(), serialized=JSON.stringify(model), saved=serialized;
    let alive=true,dirty=false,epoch=1,issued=0,pending=null,message=null;
    let oldRange=null,before=null;
    const undo=[],redo=[];
    function reportDirty(){
      const changed=serialized!==saved;
      if(changed!==dirty){dirty=changed;options.onDirtyChange?.(changed);}
    }
    function refresh(){
      buttons.undo.disabled=!undo.length;buttons.redo.disabled=!redo.length;
      buttons.save.disabled=!!pending||typeof options.onSave!=='function';
      const state=message||(pending&&pending.serialized===serialized?'saving':dirty?'dirty':'clean');
      status.dataset.state=state;status.textContent=t[state];
    }
    function selection(){
      const selection=owner.getSelection(),r=selection?.rangeCount?selection.getRangeAt(0):null;
      return r&&body.contains(r.commonAncestorContainer)?r:null;
    }
    function blockAt(n){
      const e=n?.nodeType===1?n:n?.parentElement;
      const block=e?.closest('li,h1,h2,p,div');
      if(!block||block===body||!body.contains(block))return 'paragraph';
      return block.tagName==='LI'?(block.parentElement.tagName==='OL'?'number':'bullet'):
        block.tagName==='H1'?'heading1':block.tagName==='H2'?'heading2':'paragraph';
    }
    function remember(){
      if(!alive)return;
      const r=selection();if(!r)return;
      oldRange=r.cloneRange();style.value=blockAt(r.startContainer);
      for(const m of marks)buttons[m].setAttribute('aria-pressed',String(owner.queryCommandState(m)));
    }
    on(owner,'selectionchange',remember);
    function editingSelection(){
      const keep=selection()?.cloneRange()||oldRange;
      body.focus({preventScroll:true});
      if(keep&&body.contains(keep.commonAncestorContainer)){
        const sel=owner.getSelection();sel.removeAllRanges();sel.addRange(keep);
      }else if(!selection()){
        const r=owner.createRange();r.selectNodeContents(body);r.collapse(false);
        const sel=owner.getSelection();sel.removeAllRanges();sel.addRange(r);
      }
    }
    const blockNodes=()=>Array.from(body.querySelectorAll('p,div,h1,h2,li'));
    function point(){
      if(owner.activeElement===title)return {title:true,start:title.selectionStart,end:title.selectionEnd};
      const r=selection()||oldRange;if(!r||!body.contains(r.commonAncestorContainer))return null;
      const nn=blockNodes();const bound=(n,i)=>{
        const e=n.nodeType===1?n:n.parentElement;const b=e.closest('p,div,h1,h2,li');
        const idx=nn.indexOf(b);if(idx<0)return null;
        const rr=owner.createRange();rr.selectNodeContents(b);rr.setEnd(n,i);
        return [idx,rr.toString().length];
      };
      const a=bound(r.startContainer,r.startOffset),b=bound(r.endContainer,r.endOffset);return a&&b?{a,b}:null;
    }
    function restorePoint(pt){
      if(pt?.title){title.focus({preventScroll:true});title.setSelectionRange(pt.start,pt.end);return;}
      oldRange=null;body.focus({preventScroll:true});
      const nn=blockNodes();
      const bound=([idx,offset])=>{
        const b=nn[Math.min(idx,nn.length-1)];if(!b)return [body,0];
        const walk=owner.createTreeWalker(b,4);let n,last;
        while(n=walk.nextNode()){if(offset<=n.length)return [n,offset];offset-=n.length;last=n;}
        return last?[last,last.length]:[b,0];
      };
      const r=owner.createRange();r.setStart(...bound(pt?.a||[0,0]));r.setEnd(...bound(pt?.b||[0,0]));
      const sel=owner.getSelection();sel.removeAllRanges();sel.addRange(r);remember();
    }
    function resizeTitle(){title.rows=Math.min(3,title.value.split('\n').length);}
    function draw(){title.value=model.title;resizeTitle();writeBlocks(owner,body,model.blocks);oldRange=null;}
    function pushHistory(stack,entry){
      stack.push(entry);
      // Bound both snapshot count and retained text even when a single document
      // is near the file-size limit. Keep at least its immediate undo step.
      let chars=0;
      for(let i=stack.length-1;i>=0;i--){
        chars+=stack[i].json.length;
        if(stack.length-i>64||chars>2*1024*1024){stack.splice(0,i+1);break;}
      }
    }
    function read(event){
      if(!alive)return;
      const editTitle=event?.target===title;
      // Native textareas normalize CRLF. An unrelated body edit must not change
      // imported title bytes (nor a title edit re-encode untouched rich runs).
      const next=editTitle?{title:title.value,blocks:model.blocks}:{title:model.title,blocks:readBlocks(body)};
      if(editTitle)resizeTitle();
      if(!valid(next)){
        draw();restorePoint(before);before=null;message='limit';refresh();return;
      }
      const json=JSON.stringify(next);
      if(json!==serialized){
        pushHistory(undo,{json:serialized,point:before});redo.length=0;
        model=next;serialized=json;message=null;reportDirty();refresh();
      }
      before=null;remember();
    }
    function travel(from,to){
      if(!alive||!from.length)return;
      const entry=from.pop();pushHistory(to,{json:serialized,point:point()});
      model=JSON.parse(entry.json);serialized=entry.json;draw();restorePoint(entry.point);
      before=null;message=null;reportDirty();refresh();
    }
    function rawCommand(name,value=null){
      owner.execCommand(name,false,value);read();
    }
    for(const name of marks){
      on(buttons[name],'mousedown',e=>e.preventDefault());
      on(buttons[name],'click',()=>{editingSelection();before=point();rawCommand(name);});
    }
    on(style,'change',()=>{
      const kind=style.value;editingSelection();before=point();
      const old=blockAt(selection()?.startContainer);
      if(kind==='bullet'||kind==='number'){
        if(kind!==old)rawCommand(kind==='bullet'?'insertUnorderedList':'insertOrderedList');
      }else{
        if(old==='bullet'||old==='number')rawCommand(old==='bullet'?'insertUnorderedList':'insertOrderedList');
        rawCommand('formatBlock',kind==='heading1'?'h1':kind==='heading2'?'h2':'p');
      }
      remember();
    });
    for(const [key,from,to] of [['undo',undo,redo],['redo',redo,undo]]){
      on(buttons[key],'mousedown',e=>e.preventDefault());
      on(buttons[key],'click',()=>travel(from,to));
    }
    for(const box of [body,title]){
      on(box,'beforeinput',e=>{
        if(e.inputType==='historyUndo'||e.inputType==='historyRedo'){
          if(e.cancelable){e.preventDefault();e.inputType==='historyUndo'?travel(undo,redo):travel(redo,undo);}return;
        }
        if(box===body&&['insertFromDrop','insertFromPaste','insertFromYank'].includes(e.inputType)&&e.cancelable){e.preventDefault();return;}
        before=point();
      });
      on(box,'input',read);
    }
    on(body,'paste',e=>{
      e.preventDefault();const text=e.clipboardData?.getData('text/plain');
      if(!text)return;
      if(!validText(text)||text.length>maxBytes){message='limit';refresh();return;}
      before=point();rawCommand('insertText',text.replace(/\r\n?/g,'\n'));
    });
    on(body,'drop',e=>e.preventDefault());on(body,'dragover',e=>e.preventDefault());
    function settle(job,ok){
      if(!alive||pending!==job||job.epoch!==epoch)return false;
      pending=null;
      if(ok===true)saved=job.serialized;
      message=ok===true?null:'error';reportDirty();refresh();return true;
    }
    function save(){
      if(!alive||pending||typeof options.onSave!=='function')return;
      const job={epoch,doc:copy(model),serialized,number:++issued};
      pending=job;message=null;refresh();
      const ack=(ok=true)=>settle(job,ok);
      try{
        const result=options.onSave(job.doc,ack);
        if(result&&typeof result.then==='function')Promise.resolve(result).then(ok=>{if(typeof ok==='boolean')ack(ok);},()=>ack(false));
        else if(typeof result==='boolean')ack(result);
      }catch{ack(false);}
    }
    function requestPreview(){
      if(!alive||typeof options.onPreview!=='function')return false;
      options.onPreview(copy(model));return true;
    }
    on(buttons.save,'click',save);
    on(buttons.preview,'click',requestPreview);
    on(root,'keydown',e=>{
      if(e.isComposing||e.altKey||!(e.ctrlKey||e.metaKey))return;
      const key=e.key.toLowerCase();
      if((key==='s'||key==='p')&&!e.shiftKey){e.preventDefault();e.stopPropagation();key==='s'?save():requestPreview();return;}
      if(key==='z'||(key==='y'&&!e.shiftKey)){
        e.preventDefault();e.stopPropagation();if(key==='y'||e.shiftKey)travel(redo,undo);else travel(undo,redo);
      }
    });
    draw();refresh();
    return {
      getDocument:()=>copy(model),isDirty:()=>dirty,requestPreview,
      setDocument(doc,{force=false,unsaved=false}={}){
        if(!alive)return false;
        if(!valid(doc)){message='invalid';refresh();return false;}
        if(dirty&&!force)return false;
        epoch++;pending=null;before=null;undo.length=redo.length=0;
        model=copy(doc);serialized=JSON.stringify(model);
        // An import is a new document without a native saved snapshot. Undo
        // back to the import baseline still leaves the draft unsaved.
        saved=unsaved?null:serialized;
        message=null;draw();reportDirty();refresh();return true;
      },
      // Prefer the ack closure or identity of the actual callback snapshot.
      // An untagged native reply cannot safely identify a second save.
      setSaved(snapshot){
        if(!pending || (arguments.length?pending.doc!==snapshot:issued!==1))return false;
        return settle(pending,true);
      },
      destroy(){alive=false;epoch++;pending=null;controller.abort();root.remove();oldRange=null;undo.length=redo.length=0;}
    };
  }
  window.LiteRustOfficeEditor=Object.freeze({mount});
})();
