// Host for the trusted local service UI. Native replies are matched to an
// outstanding request, never to an address, DOM window, or currently selected web tab.
(() => {
  'use strict';
  function mount(container,{language='ru',send,isActive=()=>true}) {
    const d=container.ownerDocument, w=d.defaultView, en=language==='en';
    const t=(ru,eng)=>en?eng:ru;
    let request=0, pending=null, revision=null, preview=null, editor=null, saveAs=false, dialogOpen=false, importing=null, alive=true, evidenceView=null, pendingEvidence=null, cleanView=null;
    const el=(tag,parent,text,id)=>{const node=d.createElement(tag);if(id)node.id=id;if(text)node.textContent=text;parent.append(node);return node;};
    const btn=(parent,id,label,handler)=>{const b=el('button',parent,label,id);b.type='button';b.onclick=handler;return b;};
    const root=el('div',container,null,'office-workbench');
    const actions=el('nav',root,null,'office-actions');
    const newBtn=btn(actions,'office-new',t('Новый документ','New document'),()=>change('office_new'));
    const openBtn=btn(actions,'office-open',t('Открыть документ','Open document'),()=>change('office_open'));
    const saveAsBtn=btn(actions,'office-save-as',t('Сохранить как…','Save as…'),()=>{if(pending||!revision)return;saveAs=true;editorHost.querySelector('[data-office-action=save]').click();saveAs=false;});
    btn(actions,'office-read-pdf',t('Открыть PDF для просмотра','Open PDF reader'),()=>{if(revision)sendRequest('office_pdf_open',{expected:revision});});
    const docs=btn(actions,'office-documents',t('Документы','Documents'),()=>show(false));
    const sheets=btn(actions,'office-sheets',t('Таблицы','Sheets'),()=>show(true));
    const retryBtn=btn(actions,'office-retry',t('Повторить подключение','Retry loading'),()=>{if(!pending&&!revision)sendRequest('office_load');});retryBtn.hidden=true;
    const status=el('output',root,null,'office-status');status.setAttribute('role','status');
    const docHost=el('section',root,null,'office-document');
    const layoutBox=el('fieldset',docHost,null,'office-layout');el('legend',layoutBox,t('Параметры листа для PDF','PDF page settings'));
    function layoutSelect(id,label,choices){const l=el('label',layoutBox,label);const input=el('select',l,null,id);for(const [value,name] of choices){const option=el('option',input,name);option.value=value;}input.addEventListener('change',layoutChanged);return input;}
    const paper=layoutSelect('office-paper',t('Бумага','Paper'),[['A4','A4'],['Letter','Letter']]);
    const orientation=layoutSelect('office-orientation',t('Ориентация','Orientation'),[['portrait',t('Книжная','Portrait')],['landscape',t('Альбомная','Landscape')]]);
    const marginLabel=el('label',layoutBox,t('Поля (мм)','Margins (mm)'));
    const margins=el('input',marginLabel,null,'office-margins');margins.type='number';margins.min='0';margins.max='40';margins.step='1';margins.value='15';margins.required=true;margins.addEventListener('input',layoutChanged);
    function layout(){if(!margins.checkValidity()||!Number.isInteger(margins.valueAsNumber))return null;return {paper:paper.value,orientation:orientation.value,margins:margins.valueAsNumber};}
    function layoutChanged(){if(dialogOpen)return;if(preview)invalidate();message('Параметры листа изменились. Создайте новый предпросмотр.','Page settings changed. Prepare a new preview.');}
    const sheetHost=el('section',root,null,'office-sheet-host');sheetHost.hidden=true;const evidenceHost=el('div',sheetHost,null,'office-evidence-host');
    const previewHost=el('section',docHost,null,'office-preview');previewHost.hidden=true;
    el('h2',previewHost,t('Предпросмотр содержимого','Content preview'));const previewLabel=el('p',previewHost,null,'office-preview-label');
    const previewPage=el('div',previewHost,null,'office-preview-page');
    const out=el('div',previewHost,null,'office-preview-actions');
    const pdf=btn(out,'office-pdf',t('Сохранить PDF','Save PDF'),()=>output(true));
    const print=btn(out,'office-native-print',t('Системная печать…','System print…'),()=>output(false));
    const dialogDone=btn(out,'office-dialog-done',t('Диалог закрыт','Dialog closed'),()=>{dialogOpen=false;dialogDone.hidden=true;send('office_dialog_closed',{expected:revision});busy();});dialogDone.hidden=true;
    const editorHost=el('div',docHost,null,'office-editor-host');
    docHost.insertBefore(editorHost,previewHost);
    function message(ru,eng){status.textContent=t(ru,eng)}
    function busy(){newBtn.disabled=openBtn.disabled=saveAsBtn.disabled=!!pending||dialogOpen||!!importing||!!cleanView;pdf.disabled=print.disabled=!!pending||dialogOpen||!!importing||!preview;editorHost.inert=!revision||dialogOpen||!!importing||!!cleanView||!!pending?.unlock||pending?.action==='office_load';sheetHost.inert=!revision||dialogOpen||!!importing;retryBtn.hidden=!!revision||!!pending;paper.disabled=orientation.disabled=margins.disabled=dialogOpen;}
    function sendRequest(action,extra={},job={}) {
      if(pending||dialogOpen||importing||!alive)return false;
      const id=++request;pending={id,action,...job};busy();
      try{send(action,{request:id,...extra});return true;}
      catch{pending=null;busy();return false;}
    }
    function show(sheet){docHost.hidden=sheet;sheetHost.hidden=!sheet;docs.setAttribute('aria-pressed',String(!sheet));sheets.setAttribute('aria-pressed',String(sheet));}
    function dirty(changed){if(revision)send('office_dirty',{session:revision.session,dirty:changed});}
    function invalidate(){preview=null;previewHost.hidden=true;previewPage.replaceChildren();busy();}
    function change(action){
      if(pending||!revision)return;
      const discard=editor.isDirty();
      if(discard&&!w.confirm(t('Отменить несохранённые правки текущего документа?','Discard the current unsaved changes?')))return;
      editorHost.inert=true;sendRequest(action,{expected:revision,discard},{unlock:true});
    }
    editor=w.LiteRustOfficeEditor.mount(editorHost,{language,onDirtyChange:dirty,onSave(doc,ack){
      if(!revision||cleanView||!sendRequest('office_save',{expected:revision,document:doc,save_as:saveAs},{ack}))return false;
    },onPreview(doc,isCurrent){
      if(!revision||cleanView)return;const settings=layout();if(!settings){margins.reportValidity();return;}
      invalidate();sendRequest('office_prepare',{expected:revision,document:doc,layout:settings},{doc:structuredClone(doc),layout:settings,isCurrent});
    }});
    editorHost.inert=true;
    let sheetDirty=false;
    btn(sheetHost,'office-export-xlsx',t('Экспорт XLSX · значения как текст','Export XLSX · values as text'),()=>{try{const grid=w.LiteRustOfficeSheets.calculate(sheet.getSheet()).map(row=>row.map(value=>String(value??'')));exportBytes('xlsx',w.LiteRustOfficeFormats.exportXlsx(grid));}catch{message('Не удалось подготовить XLSX.','Unable to prepare XLSX.');}});
    const cleanButton=btn(docHost,'office-clean-export',t('Чистый экспорт…','Clean export…'),()=>openCleanExport());
    const cleanHost=el('section',docHost,null,'office-clean-host');cleanHost.hidden=true;
    function openCleanExport(){
      if(!revision||pending||importing||dialogOpen||!isActive()||!w.LiteRustOfficeCleanExport)return;
      if(cleanView){cleanView.focusHeading();return;}
      try{
        cleanHost.hidden=false;
        const cleanBase=structuredClone(revision);
        cleanView=w.LiteRustOfficeCleanExport.mount(cleanHost,{language,document:structuredClone(editor.getDocument()),
          onExport(text){return new Promise(resolve=>{
            if(!revision||!isActive()||JSON.stringify(revision)!==JSON.stringify(cleanBase)){resolve(false);return;}
            // A 512 KiB preview can expand during JSON escaping. Never send
            // an envelope the native IPC bridge would drop without an ACK.
            const wire=JSON.stringify({action:'office_clean_export',request:request+1,expected:cleanBase,text});
            if(new w.TextEncoder().encode(wire).length>2100000){resolve(false);return;}
            if(!sendRequest('office_clean_export',{expected:cleanBase,text},{cleanAck:resolve}))resolve(false);
          });},
          onCancel(){
            const restoreFocus=cleanHost.contains(d.activeElement);
            cleanView?.destroy();cleanView=null;cleanHost.replaceChildren();cleanHost.hidden=true;
            if(revision)send('office_clean_preview',{session:revision.session,open:false});
            busy();if(restoreFocus)cleanButton.focus();
          }
        });
        send('office_clean_preview',{session:revision.session,open:true});busy();cleanView.focusHeading();
      }catch{cleanHost.hidden=true;cleanHost.replaceChildren();cleanView=null;message('Не удалось подготовить копию.','Unable to prepare a clean copy.');}
    }
    btn(docHost,'office-export-docx',t('Экспорт DOCX','Export DOCX'),async()=>{
      if(!alive||!revision||pending||dialogOpen||importing||!isActive())return;
      const snapshot=structuredClone(editor.getDocument());
      const job={base:structuredClone(revision),kind:'docx-export'};importing=job;busy();
      try{
        const bytes=await w.LiteRustOfficeFormats.exportDocxChecked(snapshot);
        if(!alive||importing!==job)return;
        importing=null;busy();
        if(!isActive()||JSON.stringify(revision)!==JSON.stringify(job.base)){
          message('Вкладка или документ изменились; экспорт отменён.','Tab or document changed; export cancelled.');return;
        }
        exportBytes('docx',bytes);
      }catch{if(alive&&importing===job){importing=null;busy();}if(alive)message('Не удалось подготовить DOCX.','Unable to prepare DOCX.');}
    });
    function exportBytes(kind,bytes){
      if(!revision||!(bytes instanceof w.Uint8Array)||!bytes.length||bytes.length>32*1024*1024)return;
      if(sendRequest('office_export_begin',{expected:revision,kind,total_bytes:bytes.length},{bytes,kind,base:structuredClone(revision)}))
        message('Подготовка локального файла…','Preparing local file…');
    }
    function sendChunk(job){
      const {ticket,index,bytes,base}=job;
      if(index===ticket.chunks){send('office_export_finish',{request:job.id,expected:base,id:ticket.id});return;}
      const chunk=bytes.subarray(index*65536,Math.min((index+1)*65536,bytes.length));
      // Base64 is transport only; never send a path or a giant monolithic IPC.
      let binary='';for(let off=0;off<chunk.length;off+=8192)binary+=String.fromCharCode(...chunk.subarray(off,off+8192));
      send('office_export_chunk',{request:job.id,expected:base,id:ticket.id,index,encoded:w.btoa(binary)});
    }
    function chunkReply(data){
      const job=pending;if(!job?.ticket||data?.request!==job.id||data.id!==job.ticket.id||data.index!==job.index)return false;
      if(data.ok!==true||data.complete!==(job.index+1===job.ticket.chunks)){
        send('office_export_cancel',{request:job.id,expected:job.base});return false;
      }
      job.index++;sendChunk(job);return true;
    }
    function picker(parent,id,label,kind){
      const field=el('label',parent,label);const input=el('input',field,null,id);input.type='file';input.accept='.'+kind;
      input.addEventListener('change',()=>{const file=input.files?.[0];input.value='';if(file)importFile(kind,file)});
    }
    picker(docHost,'office-import-docx',t('Импорт DOCX (базовые документы)','Import DOCX (basic documents)'),'docx');
    picker(sheetHost,'office-import-xlsx',t('Импорт XLSX (значения как текст)','Import XLSX (values as text)'),'xlsx');
    async function importFile(kind,file){
      if(!alive||!revision||pending||dialogOpen||importing||!isActive())return;
      if(!file.size||file.size>8*1024*1024){message('Неподдерживаемый размер файла.','Unsupported file size.');return;}
      const discard=kind==='docx'?editor.isDirty():sheet.isDirty();
      if(discard&&!w.confirm(t('Отменить несохранённые правки и открыть новый файл?','Discard unsaved edits and open a new file?')))return;
      const job={base:structuredClone(revision),kind};importing=job;busy();
      try{
        const bytes=new w.Uint8Array(await file.arrayBuffer());if(bytes.length!==file.size)throw Error('size');
        const imported=kind==='docx'?await w.LiteRustOfficeFormats.importDocx(bytes):await w.LiteRustOfficeFormats.importXlsx(bytes);
        if(!alive||importing!==job)return;
        importing=null;busy();
        if(!isActive()||JSON.stringify(revision)!==JSON.stringify(job.base)){
          message('Вкладка или документ изменились; импорт отменён.','Tab or document changed; import cancelled.');return;
        }
        if(kind==='docx'){
          sendRequest('office_import_document',{expected:revision,document:imported,discard},{unlock:true});
        }else{
          const next={version:1,rows:imported.map(row=>row.map(value=>({kind:'text',value})))};
          if(!sheet.setSheet(next,{force:discard,unsaved:true}))throw Error('dirty or unsupported sheet');
          message('Таблица импортирована. Сохраните локальную копию.','Sheet imported. Save a local copy.');
        }
      }catch{if(alive&&importing===job){importing=null;busy();}if(alive)message('Файл не поддерживается. Исходные правки не изменены.','Unsupported file. Existing edits remain unchanged.');}
    }
    btn(sheetHost,'office-discard-sheet',t('Очистить таблицу','Clear sheet'),()=>{
      if(!w.confirm(t('Очистить текущую таблицу и отменить её правки?','Clear the current sheet and discard its edits?')))return;
      sheet.setSheet(w.LiteRustOfficeSheets.createSheet(),{force:true});sheetDirty=false;revision&&send('office_sheet_dirty',{session:revision.session,dirty:false});
    });
    const sheet=w.LiteRustOfficeSheets.mount(sheetHost,{language,onDirtyChange(value){sheetDirty=value;if(revision)send('office_sheet_dirty',{session:revision.session,dirty:value});},onSave(snapshot,ack){
      if(!revision||!sendRequest('office_sheet_save',{expected:revision,sheet:snapshot},{sheetAck:ack}))return false;
    }});
    function receiveEvidence(data){
      if(!alive||!data)return false;
      if(!revision||pending){pendingEvidence=data;return true;}
      if(importing||dialogOpen||!isActive())return false;
      try{
        const date=new w.Date(data.unix_seconds*1000).toISOString();
        const evidence={text:data.text,url:data.url,date};
        evidenceView?.destroy();evidenceHost.replaceChildren();
        evidenceView=w.LiteRustOfficeSheets.mountEvidencePreview(evidenceHost,{language,evidence,onAdd(value){
          if(!alive||pending||importing||dialogOpen||!isActive())return false;
          const next=w.LiteRustOfficeSheets.appendEvidence(sheet.getSheet(),value);
          if(!sheet.setSheet(next,{force:true,unsaved:true}))return false;
          evidenceView=null;message('Фрагмент добавлен. Сохраните локальную таблицу.','Selection added. Save a local sheet copy.');return true;
        },onCancel(){evidenceView=null;}});
        show(true);return true;
      }catch{message('Не удалось подготовить фрагмент.','Unable to prepare selection.');return false;}
    }
    // Host export uses explicit click. Native export delivery is a later gate;
    // do not silently mark a spreadsheet saved merely on blob-download request.
    show(false);
    function output(wantPdf){
      if(!preview||!revision||pending)return;
      if(!preview.isCurrent()||JSON.stringify(layout())!==JSON.stringify(preview.layout)||!w.LiteRustOfficePrint.matchesSource(preview.snapshot,{documentId:revision.session,revision:revision.sequence})){
        message('Документ изменился. Создайте новый предпросмотр.','Document changed. Prepare a new preview.');invalidate();return;
      }
      sendRequest('office_output',{expected:revision,preview_request:preview.request,pdf:wantPdf});
    }
    function reply(data){
      if(!pending||!data||data.request!==pending.id)return false;
      const job=pending;pending=null;
      if(job.action==='office_export_begin'&&data.ok===true&&data.ticket&&!job.ticket){
        const ticket=data.ticket;
        pending=job;
        if(!/^[a-f0-9]{32}$/.test(ticket.id)||JSON.stringify(ticket.revision)!==JSON.stringify(job.base)||ticket.kind!==job.kind||ticket.total_bytes!==job.bytes.length||ticket.chunks!==Math.ceil(job.bytes.length/65536)){
          send('office_export_cancel',{request:job.id,expected:job.base});return false;
        }
        job.ticket=ticket;job.index=0;sendChunk(job);return true;
      }
      if(data.revision&&typeof data.revision.session==='string'&&Number.isInteger(data.revision.sequence))revision=data.revision;
      if(job.unlock||job.action==='office_load')editorHost.inert=false;
      if(job.ack){job.ack(data.ok===true);dirty(editor.isDirty());}
      if(job.sheetAck)job.sheetAck(data.ok===true);
      if(job.cleanAck)job.cleanAck(data.ok===true);
      function finish(){busy();send('office_ack',{request:job.id,session:revision?.session??null,dirty:editor.isDirty(),sheet_dirty:sheet.isDirty()});if(pendingEvidence&&revision){const evidence=pendingEvidence;pendingEvidence=null;receiveEvidence(evidence);}}
      if(data.ok!==true){if(data.status==='choose_new_name')message('Файл существует или изменён. Выберите новое имя через «Сохранить как…».','File exists or changed. Choose a new name using Save as.');else message('Операция не выполнена. Правки сохранены в редакторе.','Operation not completed. Edits remain in the editor.');finish();return false;}
      if(['office_load','office_new','office_open','office_import_document'].includes(job.action)){
        const unsaved=job.action==='office_import_document';
        if(!data.document||!editor.setDocument(data.document,{force:true,unsaved})){message('Документ недоступен.','Document unavailable.');finish();return false;}
        dirty(editor.isDirty());invalidate();
      }
      if(job.action==='office_prepare'){
        try{
          if(JSON.stringify(layout())!==JSON.stringify(job.layout)){invalidate();message('Параметры листа изменились. Создайте новый предпросмотр.','Page settings changed. Prepare a new preview.');finish();return false;}
          if(!job.isCurrent()){invalidate();message('Документ изменился. Создайте новый предпросмотр.','Document changed. Prepare a new preview.');finish();return false;}
          const snapshot=w.LiteRustOfficePrint.prepare(job.doc,{documentId:revision.session,revision:revision.sequence,...job.layout});
          const parsed=new w.DOMParser().parseFromString(snapshot.html,'text/html');
          previewPage.replaceChildren(d.importNode(parsed.querySelector('main'),true));
          let [width,height]=job.layout.paper==='A4'?[210,297]:[215.9,279.4];
          if(job.layout.orientation==='landscape')[width,height]=[height,width];
          previewPage.style.maxWidth=width+'mm';previewPage.style.aspectRatio=width+'/'+height;
          previewPage.style.padding='clamp(0px, '+(100*job.layout.margins/width)+'%, '+job.layout.margins+'mm)';
          previewLabel.textContent=job.layout.paper+' · '+width+' × '+height+' '+t('мм','mm')+' · '+t('поля','margins')+' '+job.layout.margins+' '+t('мм','mm')+' · '+t('разбиение на страницы в PDF','pagination in PDF');
          preview={snapshot,isCurrent:job.isCurrent,layout:job.layout,request:job.id};previewHost.hidden=false;
          message('Предпросмотр привязан к версии документа и параметрам листа.','Preview is bound to this document revision and page settings.');
        }catch{invalidate();message('Не удалось создать предпросмотр.','Unable to prepare preview.');}
      }else if(data.status==='dialog'){dialogOpen=true;dialogDone.hidden=false;message('Системный диалог запрошен. После закрытия подтвердите возврат.','System dialog requested. Confirm when it is closed.');}
      else if(data.status==='pdf')message('PDF сохранён.','PDF saved.');
      else if(data.status==='export_saved')message('Файл сохранён.','File saved.');
      else if(data.status==='clean_saved')message('Чистая копия сохранена.','Clean copy saved.');
      else if(data.status==='reader_loading')message('Открывается локальный PDF.','Opening local PDF.');
      else if(job.action==='office_import_document')message('Документ импортирован. Сохраните локальную копию.','Document imported. Save a local copy.');
      else message('Готово.','Ready.');
      finish();return true;
    }
    sendRequest('office_load');
    return {reply,chunkReply,receiveEvidence,requestPreview:()=>editor.requestPreview(),isDirty:()=>editor.isDirty()||sheet.isDirty()||!!pending||!!importing||!!cleanView||dialogOpen,prepareClose(){if(editor.isDirty()||sheet.isDirty()||pending||importing||cleanView||dialogOpen)return false;root.inert=true;return true;},unfreeze(){root.inert=false;},destroy(){alive=false;importing=null;pendingEvidence=null;evidenceView?.destroy();cleanView?.destroy();editor.destroy();sheet.destroy();root.remove();}};
  }
  window.LiteRustOfficeHost=Object.freeze({mount});
})();
