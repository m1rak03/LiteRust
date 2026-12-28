/* Local editor component. No storage, navigation, printing or external resources.
 * Mount in a trusted service UI. onSave(snapshot, ack) must acknowledge the actual
 * native write (or return a boolean / Promise<boolean>). onPreview gets a copy
 * and a predicate for whether it still represents this editor document.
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
  const imageLimit=128*1024,allImagesLimit=256*1024,sourceLimit=2*1024*1024;
  const pngSignature=[137,80,78,71,13,10,26,10];
  const crcTable=Uint32Array.from({length:256},(_,i)=>{
    let n=i;for(let k=0;k<8;k++)n=(n>>>1)^(0xedb88320&-(n&1));return n>>>0;
  });
  function crc32(bytes,start,end){
    let n=0xffffffff;for(let i=start;i<end;i++)n=(n>>>8)^crcTable[(n^bytes[i])&255];return (n^0xffffffff)>>>0;
  }
  function base64(bytes){
    let binary='';for(let i=0;i<bytes.length;i+=8192)binary+=String.fromCharCode(...bytes.subarray(i,i+8192));
    return btoa(binary);
  }
  function decoded(encoded){
    if(typeof encoded!=='string'||encoded.length>Math.ceil(imageLimit/3)*4)return null;
    try{
      const binary=atob(encoded);if(binary.length>imageLimit||btoa(binary)!==encoded)return null;
      const bytes=new Uint8Array(binary.length);for(let i=0;i<binary.length;i++)bytes[i]=binary.charCodeAt(i);return bytes;
    }catch{return null;}
  }
  // Source files may contain static palette/grayscale PNG. Reject animation,
  // dangerous/unknown metadata and malformed lengths before browser decoding.
  // Harmless text/time/EXIF chunks are not passed to the decoder at all.
  // Persisted data is the native validator's much narrower sRGB canvas subset.
  function pngInfo(bytes,source=false){
    if(!bytes||bytes.length>(source?sourceLimit:imageLimit)||bytes.length<45||
       !pngSignature.every((n,i)=>bytes[i]===n))return null;
    const v=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
    let pos=8,dimensions=null,idat=false,ended=false,count=0,idatEnded=false,idatBytes=0,zlib=[];
    const kept=[bytes.subarray(0,8)],meta=new Set();
    for(;pos<bytes.length;){
      if(++count>512||bytes.length-pos<12)return null;
      const size=v.getUint32(pos);
      if(size>bytes.length-pos-12)return null;
      const tag=String.fromCharCode(...bytes.subarray(pos+4,pos+8)),start=pos+8,end=start+size;
      if(crc32(bytes,pos+4,end)!==v.getUint32(end))return null;
      const next=end+4;
      if(!dimensions&&tag!=='IHDR')return null;
      if(idat&&tag!=='IDAT')idatEnded=true;
      let keep=true;
      if(tag==='IHDR'&&!dimensions&&size===13){
        const width=v.getUint32(start),height=v.getUint32(start+4),depth=bytes[start+8],color=bytes[start+9],
          max=source?2048:1024;
        const depths={0:[1,2,4,8,16],2:[8,16],3:[1,2,4,8],4:[8,16],6:[8,16]};
        if(!width||!height||width>max||height>max||width*height>max*max||bytes[start+10]||bytes[start+11]||
           !(source?depths[color]?.includes(depth)&&bytes[start+12]<=1:depth===8&&(color===2||color===6)&&bytes[start+12]===0))return null;
        dimensions={width,height,color,depth};
      }else if(tag==='IDAT'&&dimensions&&!idatEnded){
        idat=true;idatBytes+=size;for(let k=start;k<end&&zlib.length<2;k++)zlib.push(bytes[k]);
      }
      else if(tag==='IEND'&&idat&&size===0&&next===bytes.length){ended=true;}
      else if(['sRGB','gAMA','cHRM','pHYs'].includes(tag)&&!idat){
        if(size!=={sRGB:1,gAMA:4,cHRM:32,pHYs:9}[tag]||meta.has(tag))return null;
        meta.add(tag);
      }else if(source&&tag==='PLTE'&&!idat){
        if(!size||size>768||size%3||meta.has(tag)||[0,4].includes(dimensions.color))return null;
        meta.add(tag);
      }else if(source&&tag==='tRNS'&&!idat){
        if(meta.has(tag)||![0,2,3].includes(dimensions.color)||(dimensions.color===0?size!==2:dimensions.color===2?size!==6:!size||size>256||!meta.has('PLTE')))return null;
        meta.add(tag);
      }else if(source&&['tEXt','zTXt','iTXt','eXIf','tIME'].includes(tag)){
        // No text/EXIF metadata is sent to the media decoder or retained.
        keep=false;
      }else return null;
      if(keep)kept.push(bytes.subarray(pos,next));pos=next;
      if(ended)break;
    }
    if(!dimensions||!ended||idatBytes<6||zlib.length!==2||(zlib[0]&15)!==8||(zlib[0]>>>4)>7||
       ((zlib[0]<<8)+zlib[1])%31!==0||(zlib[1]&32)!==0||(dimensions.color===3&&!meta.has('PLTE')))return null;
    if(source){
      const clean=new Uint8Array(kept.reduce((n,chunk)=>n+chunk.length,0));let offset=0;
      for(const chunk of kept){clean.set(chunk,offset);offset+=chunk.length;}dimensions.clean=clean;
    }
    return {...dimensions,bytes:bytes.length};
  }
  // Synchronous model validation checks framing, canonical bytes and budgets.
  // Native OfficeDocument also fully decodes PNG before delivering a reopened
  // or imported model. Newly chosen files go through the actual browser decoder.
  function imageInfo(encoded,alt){
    if(!validText(alt)||alt.length>512||encode.encode(alt).length>512)return null;
    return pngInfo(decoded(encoded));
  }
  function valid(d) {
    if (!record(d) || !keys(d,['title','blocks']) || !validText(d.title) ||
        d.title.length>512 || encode.encode(d.title).length>512 || !Array.isArray(d.blocks) ||
        d.blocks.length<1 || d.blocks.length>2048) return false;
    let count=0,length=d.title.length,cells=0,images=0,imageBytes=0;
    function runs(list){
      if(!Array.isArray(list)||(count+=list.length)>4096)return false;
      for(const r of list){
        if(!record(r)||!keys(r,['text',...marks])||!validText(r.text)||
           (length+=r.text.length)>maxBytes||!marks.every(k=>!(k in r)||typeof r[k]==='boolean'))return false;
      }
      return true;
    }
    for(const block of d.blocks){
      if(!record(block))return false;
      if(block.kind==='image'){
        if(!keys(block,['kind','png','alt'])||++images>4)return false;
        const info=imageInfo(block.png,block.alt);
        if(!info||(imageBytes+=info.bytes)>allImagesLimit)return false;
      }else if(block.kind==='table'){
        if(!keys(block,['kind','rows'])||!Array.isArray(block.rows)||block.rows.length<1||block.rows.length>40)return false;
        const width=Array.isArray(block.rows[0])?block.rows[0].length:0;
        if(width<1||width>8||(cells+=block.rows.length*width)>1024)return false;
        for(const row of block.rows){
          if(!Array.isArray(row)||row.length!==width)return false;
          for(const cell of row)if(!record(cell)||!keys(cell,['runs'])||!runs(cell.runs))return false;
        }
      }else if(!keys(block,['kind','runs'])||!kinds.has(block.kind)||!runs(block.runs))return false;
    }
    return encode.encode(JSON.stringify(d)).length<=maxBytes;
  }
  const strings = {
    ru:{region:'Редактор документа',title:'Название документа',body:'Текст документа',style:'Стиль абзаца',
      paragraph:'Обычный текст',heading1:'Заголовок 1',heading2:'Заголовок 2',bullet:'Маркированный список',number:'Нумерованный список',
      bold:'Полужирный',italic:'Курсив',underline:'Подчёркивание',undo:'Отменить',redo:'Повторить',save:'Сохранить',preview:'Предпросмотр',
      image:'Вставить PNG…',imageLabel:'Изображение',imageAlt:'Описание изображения',removeImage:'Удалить изображение',confirmImage:'Удалить изображение?',
      beforeImage:'Абзац до изображения',afterImage:'Абзац после изображения',loadingImage:'Чтение локального PNG…',
      imageError:'Не удалось вставить PNG. Неподдерживаемый или повреждённый файл, либо превышен размер.',
      staleImage:'Изображение не вставлено: документ изменился во время чтения.',
      resizeImage:(a,b,c,d)=>'Уменьшить PNG с '+a+' × '+b+' до '+c+' × '+d+' пикселей? Исходный файл не изменится.',
      table:'Вставить таблицу 2 × 2',tableLabel:'Таблица',cell:(r,c)=>'Строка '+r+', столбец '+c,
      addRow:'Добавить строку',addColumn:'Добавить столбец',deleteRow:'Удалить строку',deleteColumn:'Удалить столбец',
      removeTable:'Удалить таблицу',beforeTable:'Абзац до таблицы',afterTable:'Абзац после таблицы',
      confirmRow:'Удалить выбранную строку? В ней есть данные.',confirmColumn:'Удалить выбранный столбец? В нём есть данные.',
      confirmTable:'Удалить таблицу целиком?',selected:(r,c)=>'Выбрана строка '+r+' · столбец '+c,
      clean:'Нет несохранённых изменений',dirty:'Есть несохранённые изменения',saving:'Сохранение…',error:'Не удалось сохранить. Черновик остался в редакторе.',
      invalid:'Документ имеет неподдерживаемый формат или превышает допустимый размер.',limit:'Изменение не применено: превышен размер документа или введён недопустимый символ.'},
    en:{region:'Document editor',title:'Document title',body:'Document body',style:'Paragraph style',
      paragraph:'Normal text',heading1:'Heading 1',heading2:'Heading 2',bullet:'Bulleted list',number:'Numbered list',
      bold:'Bold',italic:'Italic',underline:'Underline',undo:'Undo',redo:'Redo',save:'Save',preview:'Preview',
      image:'Insert PNG…',imageLabel:'Image',imageAlt:'Image description',removeImage:'Remove image',confirmImage:'Remove this image?',
      beforeImage:'Paragraph before image',afterImage:'Paragraph after image',loadingImage:'Reading local PNG…',
      imageError:'PNG not inserted. Unsupported or damaged file, or size limit exceeded.',
      staleImage:'Image not inserted: document changed during the read.',
      resizeImage:(a,b,c,d)=>'Reduce PNG from '+a+' × '+b+' to '+c+' × '+d+' pixels? The original file will not change.',
      table:'Insert table 2 × 2',tableLabel:'Table',cell:(r,c)=>'Row '+r+', column '+c,
      addRow:'Add row',addColumn:'Add column',deleteRow:'Delete row',deleteColumn:'Delete column',
      removeTable:'Remove table',beforeTable:'Paragraph before table',afterTable:'Paragraph after table',
      confirmRow:'Delete selected row? It contains data.',confirmColumn:'Delete selected column? It contains data.',
      confirmTable:'Remove the entire table?',selected:(r,c)=>'Selected row '+r+' · column '+c,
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
  function writeRuns(owner,parent,runs){
    for(const r of runs){
      if(!r.text)continue;
      let node=owner.createTextNode(r.text);
      for(const [m,tag] of [['underline','u'],['italic','em'],['bold','strong']])if(r[m]){
        const wrapper=owner.createElement(tag);wrapper.append(node);node=wrapper;
      }
      parent.append(node);
    }
    if(!parent.firstChild)parent.append(owner.createElement('br'));
  }
  function writeBlocks(owner,body,blocks) {
    const fragment=owner.createDocumentFragment();
    let list=null,lastKind=null;
    for(const b of blocks) {
      const isList=b.kind==='bullet'||b.kind==='number';
      if(isList&&(!list||lastKind!==b.kind)){list=owner.createElement(b.kind==='bullet'?'ul':'ol');fragment.append(list);}
      if(!isList)list=null;
      const p=owner.createElement(isList?'li':b.kind==='heading1'?'h1':b.kind==='heading2'?'h2':'p');
      writeRuns(owner,p,b.runs);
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
    button('undo','↶',bar);button('redo','↷',bar);button('table',t.table,bar);button('image',t.image,bar);
    const fileInput=el('input','image-input');fileInput.type='file';fileInput.accept='.png,image/png';fileInput.hidden=true;fileInput.dataset.officeImageInput='';
    const sheet=el('div','sheet'),body=el('div','body');sheet.append(body);
    body.contentEditable='true';body.setAttribute('role','textbox');body.setAttribute('aria-multiline','true');
    body.setAttribute('aria-label',t.body);body.spellcheck=true;
    const footer=el('div','footer'),status=el('span','status');status.setAttribute('role','status');footer.append(status);
    button('preview',t.preview,footer);button('save',t.save,footer);
    buttons.preview.disabled=typeof options.onPreview!=='function';
    root.append(titleLabel,bar,fileInput,sheet,footer);container.append(root);

    let model=EMPTY(), serialized=JSON.stringify(model), saved=serialized;
    let alive=true,dirty=false,epoch=1,issued=0,pending=null,message=null;
    let oldRange=null,oldSurface=null,before=null,surfaces=new WeakMap(),segments=[];
    let mutation=0,chooser=null,imageJob=null;
    const undo=[],redo=[];
    function reportDirty(){
      const changed=serialized!==saved;
      if(changed!==dirty){dirty=changed;options.onDirtyChange?.(changed);}
    }
    function refresh(){
      buttons.undo.disabled=!undo.length;buttons.redo.disabled=!redo.length;
      buttons.save.disabled=!!pending||typeof options.onSave!=='function';
      buttons.table.disabled=model.blocks.length>=2048||totalCells()+4>1024;
      buttons.image.disabled=!!imageJob||imageCount()>=4||imageBytes()>=allImagesLimit||model.blocks.length>=2048;
      for(const segment of segments){
        if(segment.kind==='table')refreshTable(segment);
        if(segment.kind==='image')segment.before.disabled=segment.after.disabled=model.blocks.length>=2048;
      }
      const state=message||(imageJob?'loadingImage':pending&&pending.serialized===serialized?'saving':dirty?'dirty':'clean');
      status.dataset.state=state;status.textContent=t[state];
    }
    function imageCount(){return model.blocks.filter(b=>b.kind==='image').length;}
    function imageBytes(){return model.blocks.reduce((n,b)=>n+(b.kind==='image'?(b.png.length/4*3-(b.png.endsWith('==')?2:b.png.endsWith('=')?1:0)):0),0);}
    function imageFor(node){return segments.find(s=>s.kind==='image'&&s.alt===node);}
    function totalCells(){return model.blocks.reduce((n,b)=>n+(b.kind==='table'?b.rows.length*b.rows[0].length:0),0);}
    function surfaceFor(node){
      if(!node)return null;
      for(let e=node.nodeType===1?node:node.parentElement;e&&body.contains(e);e=e.parentElement){
        const surface=surfaces.get(e);if(surface)return surface;
        if(e===body)break;
      }
      return null;
    }
    function rangeInfo(){
      const sel=owner.getSelection(),r=sel?.rangeCount?sel.getRangeAt(0):null;
      if(!r)return null;
      const surface=surfaceFor(r.startContainer);
      return surface&&surface===surfaceFor(r.endContainer)?{surface,range:r}:null;
    }
    function blockAt(n,surface){
      const e=n?.nodeType===1?n:n?.parentElement;
      const block=e?.closest('li,h1,h2,p,div');
      if(!block||block===surface.node||!surface.node.contains(block))return 'paragraph';
      return block.tagName==='LI'?(block.parentElement.tagName==='OL'?'number':'bullet'):
        block.tagName==='H1'?'heading1':block.tagName==='H2'?'heading2':'paragraph';
    }
    function remember(){
      if(!alive)return;
      if(owner.activeElement===title||imageFor(owner.activeElement)){style.disabled=true;for(const m of marks)buttons[m].disabled=true;return;}
      const info=rangeInfo();
      if(!info)return;
      const {surface,range}=info;
      oldSurface=surface;oldRange=range.cloneRange();
      style.disabled=surface.kind==='cell';for(const m of marks)buttons[m].disabled=false;
      if(surface.kind==='text')style.value=blockAt(range.startContainer,surface);
      else {surface.segment.focus=[surface.row,surface.col];refreshTable(surface.segment);}
      for(const m of marks)buttons[m].setAttribute('aria-pressed',String(owner.queryCommandState(m)));
    }
    on(owner,'selectionchange',remember);
    function currentSurface(){
      return surfaceFor(owner.activeElement)||rangeInfo()?.surface||
        (oldSurface&&body.contains(oldSurface.node)?oldSurface:null)||
        segments.find(segment=>segment.kind==='text')?.surface||
        segments.find(segment=>segment.kind==='table')?.cells[0][0]||null;
    }
    function editingSelection(){
      const info=rangeInfo(),surface=currentSurface();
      if(!surface)return null;
      const nativeSelection=owner.getSelection();
      if(body.classList.contains('office-editor__body--structured')&&nativeSelection?.rangeCount&&!nativeSelection.isCollapsed&&!info)return null;
      const keep=info?.surface===surface?info.range.cloneRange():(oldSurface===surface?oldRange:null);
      surface.node.focus({preventScroll:true});
      const sel=owner.getSelection();
      if(keep&&surfaceFor(keep.startContainer)===surface&&surfaceFor(keep.endContainer)===surface){
        sel.removeAllRanges();sel.addRange(keep);
      }else{
        const r=owner.createRange();r.selectNodeContents(surface.node);r.collapse(false);
        sel.removeAllRanges();sel.addRange(r);
      }
      remember();return surface;
    }
    const blockNodes=node=>Array.from(node.querySelectorAll('p,div,h1,h2,li'));
    function offsetWithin(node,n,i){
      const rr=owner.createRange();rr.selectNodeContents(node);rr.setEnd(n,i);return rr.toString().length;
    }
    function point(surface=null){
      if(!surface&&owner.activeElement===title)return {title:true,start:title.selectionStart,end:title.selectionEnd};
      const image=imageFor(owner.activeElement);
      if(!surface&&image)return {image:true,index:image.start,start:image.alt.selectionStart,end:image.alt.selectionEnd};
      const info=rangeInfo();surface=surface||surfaceFor(owner.activeElement)||info?.surface||oldSurface;
      if(!surface||!body.contains(surface.node))return null;
      const r=info?.surface===surface?info.range:oldSurface===surface?oldRange:null;
      if(!r||surfaceFor(r.startContainer)!==surface||surfaceFor(r.endContainer)!==surface)return null;
      if(surface.kind==='cell')return {cell:true,index:surface.segment.start,row:surface.row,col:surface.col,
        a:offsetWithin(surface.node,r.startContainer,r.startOffset),b:offsetWithin(surface.node,r.endContainer,r.endOffset)};
      const nn=blockNodes(surface.node);
      const bound=(n,i)=>{
        if(n===surface.node){
          const child=n.childNodes[i]||n.lastChild;
          const el=child?.nodeType===1?child:child?.parentElement;
          const first=el===n?null:el?.matches('p,div,h1,h2,li')?el:el?.querySelector('p,div,h1,h2,li');
          return [surface.segment.start+Math.max(0,nn.indexOf(first)),0];
        }
        const e=n.nodeType===1?n:n.parentElement;const b=e.closest('p,div,h1,h2,li');
        const idx=nn.indexOf(b);if(idx<0)return [surface.segment.start,0];
        return [surface.segment.start+idx,offsetWithin(b,n,i)];
      };
      return {index:surface.segment.start,a:bound(r.startContainer,r.startOffset),b:bound(r.endContainer,r.endOffset)};
    }
    function offsetPoint(node,offset){
      const walk=owner.createTreeWalker(node,4);let n,last;
      while(n=walk.nextNode()){if(offset<=n.length)return [n,offset];offset-=n.length;last=n;}
      return last?[last,last.length]:[node,0];
    }
    function restorePoint(pt){
      if(pt?.title){title.focus({preventScroll:true});title.setSelectionRange(pt.start,pt.end);return;}
      if(pt?.image){
        const image=segments.find(s=>s.kind==='image'&&s.start===pt.index);
        if(image){image.alt.focus();image.alt.setSelectionRange(pt.start??0,pt.end??pt.start??0);return;}
      }
      oldRange=null;oldSurface=null;
      const seg=pt?.cell?segments.find(s=>s.kind==='table'&&s.start===pt.index):
        segments.find(s=>s.kind==='text'&&(pt?.a?.[0]??0)>=s.start&&(pt?.a?.[0]??0)<s.start+s.count);
      if(seg?.kind==='table'){
        const row=Math.min(pt.row,seg.cells.length-1),col=Math.min(pt.col,seg.cells[0].length-1);
        const node=seg.cells[row][col].node;node.focus();
        const r=owner.createRange();r.setStart(...offsetPoint(node,pt.a??0));r.setEnd(...offsetPoint(node,pt.b??pt.a??0));
        const sel=owner.getSelection();sel.removeAllRanges();sel.addRange(r);remember();return;
      }
      const surface=seg?.surface||currentSurface();
      if(!surface)return;
      surface.node.focus({preventScroll:true});
      const r=owner.createRange();
      if(surface.kind==='cell'){
        r.selectNodeContents(surface.node);r.collapse(true);
      }else{
        const nn=blockNodes(surface.node);
        const bound=([idx,offset])=>{
          const b=nn[Math.min(Math.max(0,idx-surface.segment.start),nn.length-1)]||surface.node;
          return offsetPoint(b,offset);
        };
        r.setStart(...bound(pt?.a||[surface.segment.start,0]));
        r.setEnd(...bound(pt?.b||pt?.a||[surface.segment.start,0]));
      }
      const sel=owner.getSelection();sel.removeAllRanges();sel.addRange(r);remember();
    }
    function resizeTitle(){title.rows=Math.min(3,title.value.split('\n').length);}
    function editable(node,label){
      node.contentEditable='true';node.setAttribute('role','textbox');node.setAttribute('aria-multiline','true');
      node.setAttribute('aria-label',label);node.spellcheck=true;
    }
    function newText(node,blocks,start){
      editable(node,node===body?t.body:t.body+' '+(segments.filter(s=>s.kind==='text').length+1));
      node.dataset.officeText='';
      const segment={kind:'text',start,count:blocks.length,node};
      const surface={kind:'text',segment,node};segment.surface=surface;surfaces.set(node,surface);segments.push(segment);
      writeBlocks(owner,node,blocks);
    }
    function refreshTable(segment){
      const rows=model.blocks[segment.start]?.rows;if(!rows)return;
      const [r,c]=segment.focus;
      const controls=segment.controls;
      controls['add-row'].disabled=rows.length>=40||totalCells()+rows[0].length>1024;
      controls['add-column'].disabled=rows[0].length>=8||totalCells()+rows.length>1024;
      controls['delete-row'].disabled=rows.length<=1;
      controls['delete-column'].disabled=rows[0].length<=1;
      controls['before'].disabled=controls['after'].disabled=model.blocks.length>=2048;
      segment.selected.textContent=t.selected(r+1,c+1);
      controls['delete-row'].setAttribute('aria-label',t.deleteRow+' '+(r+1));
      controls['delete-column'].setAttribute('aria-label',t.deleteColumn+' '+(c+1));
      for(const line of segment.cells)for(const cell of line)cell.node.toggleAttribute('data-selected',cell.row===r&&cell.col===c);
    }
    function tableChange(segment,action){
      if(!alive||!segments.includes(segment))return;
      const index=segment.start,rows=model.blocks[index].rows,[r,c]=segment.focus;
      const next=copy(model),target=next.blocks[index].rows;
      const cell=()=>({runs:[]});
      let focus={cell:true,index,row:r,col:c,a:0,b:0};
      if(action==='add-row'){
        target.push(Array.from({length:target[0].length},cell));focus.row=target.length-1;
      }else if(action==='add-column'){
        for(const row of target)row.push(cell());focus.col=target[0].length-1;
      }else if(action==='delete-row'){
        if(rows.length<=1)return;
        if(rows[r].some(c=>c.runs.some(run=>run.text))&&!w.confirm(t.confirmRow))return;
        target.splice(r,1);focus.row=Math.min(r,target.length-1);
      }else if(action==='delete-column'){
        if(rows[0].length<=1)return;
        if(rows.some(row=>row[c].runs.some(run=>run.text))&&!w.confirm(t.confirmColumn))return;
        for(const row of target)row.splice(c,1);focus.col=Math.min(c,target[0].length-1);
      }else if(action==='remove'){
        if(!w.confirm(t.confirmTable))return;
        next.blocks.splice(index,1);
        if(!next.blocks.length)next.blocks.push({kind:'paragraph',runs:[]});
        focus={index, a:[Math.min(index,next.blocks.length-1),0], b:[Math.min(index,next.blocks.length-1),0]};
      }else if(action==='before'||action==='after'){
        const n=index+(action==='after'?1:0);next.blocks.splice(n,0,{kind:'paragraph',runs:[]});
        focus={index:n,a:[n,0],b:[n,0]};
      }else return;
      commitStructure(next,focus);
    }
    function newTable(block,start){
      const ordinal=segments.filter(s=>s.kind==='table').length+1;
      const node=el('section','table');node.dataset.officeTable='';node.setAttribute('aria-label',t.tableLabel+' '+ordinal);
      const nav=el('div','table-controls'),selected=el('span','table-selected');
      nav.append(selected);node.append(nav);
      const segment={kind:'table',start,count:1,focus:[0,0],cells:[],controls:{},selected,node};
      segments.push(segment);
      for(const [action,caption] of [['add-row',t.addRow],['add-column',t.addColumn],['delete-row',t.deleteRow],
          ['delete-column',t.deleteColumn],['before',t.beforeTable],['after',t.afterTable],['remove',t.removeTable]]){
        const b=el('button','table-control',caption);b.type='button';b.dataset.officeTableAction=action;
        b.onmousedown=e=>e.preventDefault();b.onclick=()=>{if(!b.disabled)tableChange(segment,action);};
        nav.append(b);segment.controls[action]=b;
      }
      const scroll=el('div','table-scroll'),table=owner.createElement('table');
      // Fixed minimum per column belongs to table width, not overflow of its
      // cells into adjacent columns. Narrow pages scroll only this widget.
      table.style.minWidth=(block.rows[0].length*4.6)+'rem';
      table.setAttribute('aria-label',t.tableLabel+' '+ordinal);
      const tbody=owner.createElement('tbody');table.append(tbody);scroll.append(table);node.append(scroll);
      for(const [r,row] of block.rows.entries()){
        const tr=owner.createElement('tr'),line=[];tbody.append(tr);segment.cells.push(line);
        for(const [c,cell] of row.entries()){
          const td=owner.createElement('td'),box=el('div','table-cell');
          box.dataset.officeCell=r+':'+c;editable(box,t.tableLabel+' '+ordinal+', '+t.cell(r+1,c+1));box.tabIndex=0;
          td.append(box);tr.append(td);writeRuns(owner,box,cell.runs);
          const surface={kind:'cell',segment,row:r,col:c,node:box};surfaces.set(box,surface);line.push(surface);
        }
      }
      body.append(node);refreshTable(segment);
    }
    function imageChange(segment,action){
      if(!alive||!segments.includes(segment))return;
      const index=segment.start,next=copy(model);
      let focus;
      if(action==='remove'){
        if(!w.confirm(t.confirmImage))return;
        next.blocks.splice(index,1);if(!next.blocks.length)next.blocks.push({kind:'paragraph',runs:[]});
        const n=Math.min(index,next.blocks.length-1);focus={index:n,a:[n,0],b:[n,0]};
      }else{
        const n=index+(action==='after'?1:0);next.blocks.splice(n,0,{kind:'paragraph',runs:[]});
        focus={index:n,a:[n,0],b:[n,0]};
      }
      commitStructure(next,focus);
    }
    function newImage(block,start){
      const info=imageInfo(block.png,block.alt);if(!info)return;
      const ordinal=segments.filter(s=>s.kind==='image').length+1;
      const node=el('section','image');node.dataset.officeImage='';node.setAttribute('aria-label',t.imageLabel+' '+ordinal);
      const picture=owner.createElement('img');picture.alt=block.alt;
      picture.width=info.width;picture.height=info.height;
      // No supplied URI: this is a MIME + canonical base64 we validated above.
      picture.src='data:image/png;base64,'+block.png;
      picture.onerror=()=>{if(alive&&body.contains(node)){message='imageError';refresh();}};
      node.append(picture);
      const label=el('label','image-alt-label',t.imageAlt),alt=el('textarea','image-alt');alt.rows=1;alt.dataset.officeImageAlt='';
      alt.value=block.alt;label.append(alt);node.append(label);
      const nav=el('div','image-controls');node.append(nav);
      const segment={kind:'image',start,count:1,node,picture,alt};
      for(const [action,caption] of [['before',t.beforeImage],['after',t.afterImage],['remove',t.removeImage]]){
        const b=el('button','image-control',caption);b.type='button';b.dataset.officeImageAction=action;b.onmousedown=e=>e.preventDefault();
        b.onclick=()=>{if(!b.disabled)imageChange(segment,action);};nav.append(b);segment[action]=b;
      }
      body.append(node);segments.push(segment);
    }
    function draw(){
      title.value=model.title;resizeTitle();body.replaceChildren();segments=[];surfaces=new WeakMap();oldRange=null;oldSurface=null;
      const hasRich=model.blocks.some(b=>b.kind==='table'||b.kind==='image');
      if(!hasRich){body.classList.remove('office-editor__body--structured');newText(body,model.blocks,0);style.disabled=false;return;}
      body.classList.add('office-editor__body--structured');body.removeAttribute('contenteditable');body.removeAttribute('aria-multiline');body.removeAttribute('data-office-text');
      body.setAttribute('role','group');body.setAttribute('aria-label',t.body);
      for(let i=0;i<model.blocks.length;){
        const block=model.blocks[i];
        if(block.kind==='table'){newTable(block,i++);continue;}
        if(block.kind==='image'){newImage(block,i++);continue;}
        let end=i+1;while(end<model.blocks.length&&kinds.has(model.blocks[end].kind))end++;
        const island=el('div','text-island');body.append(island);newText(island,model.blocks.slice(i,end),i);i=end;
      }
      style.disabled=!segments.some(s=>s.kind==='text');
    }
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
    function setModel(next,pt){
      const json=JSON.stringify(next);
      if(json===serialized)return false;
      pushHistory(undo,{json:serialized,point:pt});redo.length=0;
      model=next;serialized=json;mutation++;message=null;return true;
    }
    function invalidEdit(pt){draw();restorePoint(pt);before=null;message='limit';refresh();}
    function commitStructure(next,focus){
      const pt=point();
      if(!valid(next)){message='limit';refresh();return;}
      if(!setModel(next,pt))return;
      draw();restorePoint(focus);before=null;reportDirty();refresh();
    }
    function insertTable(){
      const pt=point(),next=copy(model);
      // Insert AFTER the current text block (or selected table), never split
      // its text. At document end a new paragraph provides a continuation.
      const index=pt?.cell||pt?.image?pt.index+1:pt?.a?pt.a[0]+1:next.blocks.length;
      const at=Math.min(Math.max(index,0),next.blocks.length);
      next.blocks.splice(at,0,{kind:'table',rows:Array.from({length:2},()=>Array.from({length:2},()=>({runs:[]})))});
      if(at===next.blocks.length-1)next.blocks.push({kind:'paragraph',runs:[]});
      commitStructure(next,{cell:true,index:at,row:0,col:0,a:0,b:0});
    }
    function imagePosition(){
      const pt=point();
      return Math.min(model.blocks.length,Math.max(0,pt?.cell||pt?.image?pt.index+1:pt?.a?pt.a[0]+1:model.blocks.length));
    }
    function pickerJob(){return {epoch,mutation,at:imagePosition()};}
    on(buttons.image,'mousedown',e=>e.preventDefault());
    on(buttons.image,'click',()=>{chooser=pickerJob();fileInput.click();});
    async function chooseImage(file,job){
      if(!file||file.size>sourceLimit||file.size<45||imageCount()>=4||imageBytes()>=allImagesLimit)throw Error('PNG');
      const bytes=new Uint8Array(await file.arrayBuffer());
      if(bytes.length!==file.size)throw Error('PNG');
      const info=pngInfo(bytes,true);
      if(!info)throw Error('PNG');
      if(!currentImageJob(job))return;
      let bitmap=null,canvas=null;
      try{
        bitmap=await w.createImageBitmap(new w.Blob([info.clean],{type:'image/png'}));
        if(!currentImageJob(job))return;
        if(bitmap.width!==info.width||bitmap.height!==info.height)throw Error('PNG');
        canvas=owner.createElement('canvas');
        const ratio=Math.min(1,1024/Math.max(info.width,info.height));
        let width=Math.max(1,Math.floor(info.width*ratio)),height=Math.max(1,Math.floor(info.height*ratio));
        for(let i=0;i<12;i++){
          if(!currentImageJob(job))return;
          canvas.width=width;canvas.height=height;
          const ctx=canvas.getContext('2d',{alpha:true,colorSpace:'srgb'});
          if(!ctx)throw Error('PNG');
          ctx.imageSmoothingQuality='high';ctx.drawImage(bitmap,0,0,width,height);
          const blob=await new Promise(resolve=>canvas.toBlob(resolve,'image/png'));
          if(!currentImageJob(job))return;
          if(!blob)throw Error('PNG');
          if(blob.size<=imageLimit&&blob.size+imageBytes()<=allImagesLimit){
            const output=new Uint8Array(await blob.arrayBuffer());
            if(!currentImageJob(job))return;
            const encoded=base64(output),verified=imageInfo(encoded,'');
            if(!verified||verified.width!==width||verified.height!==height)throw Error('PNG');
            const next=copy(model);
            next.blocks.splice(job.at,0,{kind:'image',png:encoded,alt:''});
            if(job.at===next.blocks.length-1)next.blocks.push({kind:'paragraph',runs:[]});
            if(valid(next)){
              if((width!==info.width||height!==info.height)&&!w.confirm(t.resizeImage(info.width,info.height,width,height)))return;
              if(!currentImageJob(job))return;
              // Clear the loading state before commit and focus; file bytes are
              // never written or altered. Only the confirmed document receives them.
              imageJob=null;commitStructure(next,{image:true,index:job.at,start:0,end:0});return;
            }
          }
          if(width===1&&height===1)break;
          width=Math.max(1,Math.floor(width*.75));height=Math.max(1,Math.floor(height*.75));
        }
        throw Error('PNG');
      }finally{
        bitmap?.close();
        if(canvas){canvas.width=0;canvas.height=0;}
      }
    }
    function currentImageJob(job){return alive&&imageJob===job&&job.epoch===epoch&&job.mutation===mutation;}
    on(fileInput,'change',()=>{
      const file=fileInput.files?.[0],job=chooser||pickerJob();chooser=null;fileInput.value='';
      if(!file||!alive)return;
      if(job.epoch!==epoch||job.mutation!==mutation){message='staleImage';refresh();return;}
      imageJob=job;message=null;refresh();
      chooseImage(file,job).catch(()=>{if(currentImageJob(job))message='imageError';}).finally(()=>{
        if(imageJob!==job)return;
        if(job.epoch===epoch&&job.mutation!==mutation)message='staleImage';
        imageJob=null;if(alive)refresh();
      });
    });
    function reindex(){
      let index=0;
      for(const segment of segments){segment.start=index;index+=segment.count;}
    }
    function cellRuns(node){
      const result=[];
      for(const [i,block] of readBlocks(node).entries()){
        if(i)result.push({text:'\n'});
        result.push(...block.runs);
      }
      return result;
    }
    function read(event,surface=null){
      if(!alive)return;
      const editTitle=event?.target===title,image=imageFor(event?.target);
      surface=surface||surfaceFor(event?.target);
      if(surface&&surfaceFor(surface.node)!==surface)return;
      if(!editTitle&&!surface&&!image)return;
      // Replace only the edited text island or cell. Untouched cell data,
      // including explicit false flags and run boundaries, is never re-read.
      let next,count;
      if(editTitle){
        next={title:title.value,blocks:model.blocks};resizeTitle();
      }else if(image){
        const blocks=model.blocks.slice();blocks[image.start]={...blocks[image.start],alt:image.alt.value};next={title:model.title,blocks};
      }else{
        const blocks=model.blocks.slice(),segment=surface.segment;
        if(surface.kind==='cell'){
          const rows=blocks[segment.start].rows.map(row=>row.slice());
          rows[surface.row][surface.col]={runs:cellRuns(surface.node)};
          blocks[segment.start]={kind:'table',rows};
        }else{
          const replacement=readBlocks(surface.node);count=replacement.length;
          blocks.splice(segment.start,segment.count,...replacement);
        }
        next={title:model.title,blocks};
      }
      if(!valid(next)){invalidEdit(before);return;}
      if(setModel(next,before)){
        if(count!==undefined){surface.segment.count=count;reindex();}
        if(image)image.picture.alt=image.alt.value;reportDirty();refresh();
      }
      before=null;remember();
    }
    function travel(from,to){
      if(!alive||!from.length)return;
      const entry=from.pop();pushHistory(to,{json:serialized,point:point()});
      model=JSON.parse(entry.json);serialized=entry.json;mutation++;draw();restorePoint(entry.point);
      before=null;message=null;reportDirty();refresh();
    }
    function rawCommand(name,value=null,surface=currentSurface()){
      if(!surface)return;
      owner.execCommand(name,false,value);read(null,surface);
    }
    for(const name of marks){
      on(buttons[name],'mousedown',e=>e.preventDefault());
      on(buttons[name],'click',()=>{const surface=editingSelection();if(!surface)return;before=point(surface);rawCommand(name,null,surface);});
    }
    on(style,'change',()=>{
      const kind=style.value,surface=editingSelection();
      if(!surface||surface.kind!=='text')return;
      before=point(surface);
      const old=blockAt(rangeInfo()?.range.startContainer,surface);
      if(kind==='bullet'||kind==='number'){
        if(kind!==old)rawCommand(kind==='bullet'?'insertUnorderedList':'insertOrderedList',null,surface);
      }else{
        if(old==='bullet'||old==='number')rawCommand(old==='bullet'?'insertUnorderedList':'insertOrderedList',null,surface);
        rawCommand('formatBlock',kind==='heading1'?'h1':kind==='heading2'?'h2':'p',surface);
      }
      remember();
    });
    on(buttons.table,'mousedown',e=>e.preventDefault());
    on(buttons.table,'click',insertTable);
    for(const [key,from,to] of [['undo',undo,redo],['redo',redo,undo]]){
      on(buttons[key],'mousedown',e=>e.preventDefault());
      on(buttons[key],'click',()=>travel(from,to));
    }
    on(root,'focusin',e=>{
      const surface=surfaceFor(e.target);
      if(e.target===title||imageFor(e.target)){style.disabled=true;for(const m of marks)buttons[m].disabled=true;}
      else if(surface?.kind==='cell'){surface.segment.focus=[surface.row,surface.col];style.disabled=true;for(const m of marks)buttons[m].disabled=false;refreshTable(surface.segment);}
      else if(surface){style.disabled=false;for(const m of marks)buttons[m].disabled=false;}
    });
    on(root,'beforeinput',e=>{
      const surface=surfaceFor(e.target);
      if(e.target!==title&&!surface&&!imageFor(e.target))return;
      if(e.inputType==='historyUndo'||e.inputType==='historyRedo'){
        if(e.cancelable){e.preventDefault();e.inputType==='historyUndo'?travel(undo,redo):travel(redo,undo);}return;
      }
      if(surface&&e.cancelable){
        if(['insertFromDrop','insertFromPaste','insertFromYank'].includes(e.inputType)){e.preventDefault();return;}
        // In structured mode a native selection spanning editing islands is
        // not a model operation. Require an editable range in this island.
        if(body.classList.contains('office-editor__body--structured')){
          const selection=owner.getSelection();
          if(selection?.rangeCount&&!selection.isCollapsed&&rangeInfo()?.surface!==surface){e.preventDefault();return;}
        }
      }
      before=point(surface);
    });
    on(root,'input',e=>read(e));
    on(body,'paste',e=>{
      if(imageFor(e.target))return; // Plain description textarea: its input handler validates the result.
      const surface=surfaceFor(e.target);e.preventDefault();const text=e.clipboardData?.getData('text/plain');
      if(!surface||!text)return;
      const sel=owner.getSelection();
      if(body.classList.contains('office-editor__body--structured')&&sel?.rangeCount&&!sel.isCollapsed&&rangeInfo()?.surface!==surface)return;
      if(!validText(text)||text.length>maxBytes){message='limit';refresh();return;}
      before=point(surface);rawCommand('insertText',text.replace(/\r\n?/g,'\n'),surface);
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
      const documentEpoch=epoch, snapshot=serialized;
      options.onPreview(JSON.parse(snapshot),()=>alive&&epoch===documentEpoch&&serialized===snapshot);return true;
    }
    on(buttons.save,'click',save);
    on(buttons.preview,'click',requestPreview);
    on(root,'keydown',e=>{
      const surface=surfaceFor(e.target);
      if(e.key==='Tab'&&surface?.kind==='cell'&&!e.ctrlKey&&!e.metaKey&&!e.altKey){
        const cells=surface.segment.cells.flat(),index=cells.indexOf(surface)+(e.shiftKey?-1:1);
        if(index>=0&&index<cells.length){e.preventDefault();cells[index].node.focus();return;}
        // First/last cell releases focus to the ordinary tab order.
      }
      if(e.isComposing||e.altKey||!(e.ctrlKey||e.metaKey))return;
      // Non-Latin layouts report the printed letter (e.g. Ctrl+ы), not
      // "s". Keep logical Latin shortcuts for layouts like QWERTZ/Dvorak.
      const key=/^\p{L}$/u.test(e.key)&&!/\p{Script=Latin}/u.test(e.key)&&/^Key[A-Z]$/.test(e.code)
        ?e.code.slice(3).toLowerCase():e.key.toLowerCase();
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
        epoch++;mutation++;pending=null;imageJob=null;before=null;undo.length=redo.length=0;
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
      destroy(){alive=false;epoch++;mutation++;pending=null;imageJob=null;chooser=null;controller.abort();root.remove();oldRange=null;oldSurface=null;segments=[];surfaces=new WeakMap();undo.length=redo.length=0;}
    };
  }
  window.LiteRustOfficeEditor=Object.freeze({mount});
})();
