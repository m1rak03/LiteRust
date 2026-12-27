// Host for the trusted local service UI. Native replies are matched to an
// outstanding request, never to an address, DOM window, or currently selected web tab.
(() => {
  'use strict';
  function mount(container,{language='ru',send}) {
    const d=container.ownerDocument, w=d.defaultView, en=language==='en';
    const t=(ru,eng)=>en?eng:ru;
    let request=0, pending=null, revision=null, preview=null, editor=null, saveAs=false, dialogOpen=false;
    const el=(tag,parent,text,id)=>{const node=d.createElement(tag);if(id)node.id=id;if(text)node.textContent=text;parent.append(node);return node;};
    const btn=(parent,id,label,handler)=>{const b=el('button',parent,label,id);b.type='button';b.onclick=handler;return b;};
    const root=el('div',container,null,'office-workbench');
    const actions=el('nav',root,null,'office-actions');
    const newBtn=btn(actions,'office-new',t('Новый документ','New document'),()=>change('office_new'));
    const openBtn=btn(actions,'office-open',t('Открыть документ','Open document'),()=>change('office_open'));
    const saveAsBtn=btn(actions,'office-save-as',t('Сохранить как…','Save as…'),()=>{if(pending||!revision)return;saveAs=true;editorHost.querySelector('[data-office-action=save]').click();saveAs=false;});
    const docs=btn(actions,'office-documents',t('Документы','Documents'),()=>show(false));
    const sheets=btn(actions,'office-sheets',t('Таблицы','Sheets'),()=>show(true));
    const retryBtn=btn(actions,'office-retry',t('Повторить подключение','Retry loading'),()=>{if(!pending&&!revision)sendRequest('office_load');});retryBtn.hidden=true;
    const status=el('output',root,null,'office-status');status.setAttribute('role','status');
    const docHost=el('section',root,null,'office-document');
    const sheetHost=el('section',root,null,'office-sheet-host');sheetHost.hidden=true;
    const previewHost=el('section',docHost,null,'office-preview');previewHost.hidden=true;
    const heading=el('h2',previewHost,t('Предпросмотр документа','Document preview'));
    const previewPage=el('div',previewHost,null,'office-preview-page');
    const out=el('div',previewHost,null,'office-preview-actions');
    const pdf=btn(out,'office-pdf',t('Сохранить PDF','Save PDF'),()=>output(true));
    const print=btn(out,'office-native-print',t('Системная печать…','System print…'),()=>output(false));
    const dialogDone=btn(out,'office-dialog-done',t('Диалог закрыт','Dialog closed'),()=>{dialogOpen=false;dialogDone.hidden=true;send('office_dialog_closed',{expected:revision});busy();});dialogDone.hidden=true;
    const editorHost=el('div',docHost,null,'office-editor-host');
    docHost.insertBefore(editorHost,previewHost);
    function message(ru,eng){status.textContent=t(ru,eng)}
    function busy(){newBtn.disabled=openBtn.disabled=saveAsBtn.disabled=!!pending||dialogOpen;pdf.disabled=print.disabled=!!pending||dialogOpen||!preview;editorHost.inert=!revision||dialogOpen||!!pending?.unlock||pending?.action==='office_load';sheetHost.inert=!revision||dialogOpen;retryBtn.hidden=!!revision||!!pending;}
    function sendRequest(action,extra={},job={}) {
      if(pending||dialogOpen)return false;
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
      if(!revision||!sendRequest('office_save',{expected:revision,document:doc,save_as:saveAs},{ack}))return false;
    },onPreview(doc){
      if(!revision)return;
      invalidate();sendRequest('office_prepare',{expected:revision,document:doc},{doc:structuredClone(doc)});
    }});
    editorHost.inert=true;
    let sheetDirty=false;
    btn(sheetHost,'office-export-xlsx',t('Экспорт XLSX · значения как текст','Export XLSX · values as text'),()=>{try{const grid=w.LiteRustOfficeSheets.calculate(sheet.getSheet()).map(row=>row.map(value=>String(value??'')));download('LiteRust.xlsx','application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',w.LiteRustOfficeFormats.exportXlsx(grid));}catch{message('Не удалось подготовить XLSX.','Unable to prepare XLSX.');}});
    btn(docHost,'office-export-docx',t('Экспорт DOCX','Export DOCX'),()=>{try{download('LiteRust.docx','application/vnd.openxmlformats-officedocument.wordprocessingml.document',w.LiteRustOfficeFormats.exportDocx(editor.getDocument()));}catch{message('Не удалось подготовить DOCX.','Unable to prepare DOCX.');}});
    function download(name,mime,bytes){const url=w.URL.createObjectURL(new w.Blob([bytes],{type:mime}));const a=el('a',root);a.href=url;a.download=name;try{a.click();message('Файл передан для скачивания. Проверьте сохранение.','Download requested. Check the saved file.');}finally{a.remove();w.setTimeout(()=>w.URL.revokeObjectURL(url),30000);}}
    btn(sheetHost,'office-discard-sheet',t('Очистить таблицу','Clear sheet'),()=>{
      if(!w.confirm(t('Очистить текущую таблицу и отменить её правки?','Clear the current sheet and discard its edits?')))return;
      sheet.setSheet(w.LiteRustOfficeSheets.createSheet(),{force:true});sheetDirty=false;revision&&send('office_sheet_dirty',{session:revision.session,dirty:false});
    });
    const sheet=w.LiteRustOfficeSheets.mount(sheetHost,{language,onDirtyChange(value){sheetDirty=value;if(revision)send('office_sheet_dirty',{session:revision.session,dirty:value});},onSave(snapshot,ack){
      if(!revision||!sendRequest('office_sheet_save',{expected:revision,sheet:snapshot},{sheetAck:ack}))return false;
    }});
    // Host export uses explicit click. Native export delivery is a later gate;
    // do not silently mark a spreadsheet saved merely on blob-download request.
    show(false);
    function output(wantPdf){
      if(!preview||!revision||pending)return;
      if(JSON.stringify(editor.getDocument())!==preview.model||!w.LiteRustOfficePrint.matchesSource(preview.snapshot,{documentId:revision.session,revision:revision.sequence})){
        message('Документ изменился. Создайте новый предпросмотр.','Document changed. Prepare a new preview.');invalidate();return;
      }
      sendRequest('office_output',{expected:revision,pdf:wantPdf});
    }
    function reply(data){
      if(!pending||!data||data.request!==pending.id)return false;
      const job=pending;pending=null;
      if(data.revision&&typeof data.revision.session==='string'&&Number.isInteger(data.revision.sequence))revision=data.revision;
      if(job.unlock||job.action==='office_load')editorHost.inert=false;
      if(job.ack){job.ack(data.ok===true);dirty(editor.isDirty());}
      if(job.sheetAck)job.sheetAck(data.ok===true);
      function finish(){busy();send('office_ack',{request:job.id,session:revision?.session??null,dirty:editor.isDirty(),sheet_dirty:sheet.isDirty()});}
      if(data.ok!==true){if(data.status==='choose_new_name')message('Файл существует или изменён. Выберите новое имя через «Сохранить как…».','File exists or changed. Choose a new name using Save as.');else message('Операция не выполнена. Правки сохранены в редакторе.','Operation not completed. Edits remain in the editor.');finish();return false;}
      if(['office_load','office_new','office_open'].includes(job.action)){
        if(!data.document||!editor.setDocument(data.document,{force:true})){message('Документ недоступен.','Document unavailable.');finish();return false;}
        dirty(false);invalidate();
      }
      if(job.action==='office_prepare'){
        try{
          const snapshot=w.LiteRustOfficePrint.prepare(job.doc,{documentId:revision.session,revision:revision.sequence,paper:'A4',orientation:'portrait',margins:15});
          const parsed=new w.DOMParser().parseFromString(snapshot.html,'text/html');
          previewPage.replaceChildren(d.importNode(parsed.querySelector('main'),true));
          preview={snapshot,model:JSON.stringify(job.doc)};previewHost.hidden=false;
          message('Предпросмотр привязан к версии документа.','Preview is bound to this document revision.');
        }catch{invalidate();message('Не удалось создать предпросмотр.','Unable to prepare preview.');}
      }else if(data.status==='dialog'){dialogOpen=true;dialogDone.hidden=false;message('Системный диалог запрошен. После закрытия подтвердите возврат.','System dialog requested. Confirm when it is closed.');}
      else if(data.status==='pdf')message('PDF сохранён.','PDF saved.');
      else message('Готово.','Ready.');
      finish();return true;
    }
    sendRequest('office_load');
    return {reply,requestPreview:()=>editor.requestPreview(),isDirty:()=>editor.isDirty()||sheet.isDirty()||!!pending||dialogOpen,prepareClose(){if(editor.isDirty()||sheet.isDirty()||pending||dialogOpen)return false;root.inert=true;return true;},unfreeze(){root.inert=false;},destroy(){editor.destroy();sheet.destroy();root.remove();}};
  }
  window.LiteRustOfficeHost=Object.freeze({mount});
})();
