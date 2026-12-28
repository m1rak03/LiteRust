'use strict';
window.homeState=__HOME_JSON__;
const homeBookmarks=__BOOKMARKS_JSON__,homeIcons=__HOME_ICONS__;
const homeLabels={logo:'Логотип',services:'Почта и профиль',clock:'Часы',date:'Дата',title:'Заголовок',subtitle:'Подпись',search:'Поиск',sites:'Быстрые сайты'};
const cloneHome=value=>JSON.parse(JSON.stringify(value));
// Always retain the latest state acknowledged by the Rust host. Cancelling a
// local draft never sends a save or rolls back another tab's changes.
let homeSynced=cloneHome(homeState);
const sameHome=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
let homeEditing=false,homeUndo=[],homeSelected='search',tileEditing=-1,homeDrag=null,tileDrag=null,tileTrigger=null;
let tileConflict=false,tileGuardMessage='';
// Home save transport: a rejected oversized command must keep the draft visible.
window.homeSend=command=>{
  const target='literust://home/?data='+encodeURIComponent(JSON.stringify(command));
  if(target.length>98000){homeStatus('Слишком много данных для одного сохранения. Сократите длинные ссылки.');return false;}
  location.assign(target);
  return true;
};
function setHomeEditing(editing){
  homeEditing=editing;editor.hidden=!editing;
  document.body.classList.toggle('home-editing',editing);
  applyHomeLayout();renderHomeControls();
}
function saveHome(){
  if(window.homeSend({action:'save_home',value:homeState})===false){
    if(!homeEditing)setHomeEditing(true);
    return false;
  }
  homeStatus('Изменения отправлены на сохранение.');
  return true;
}
function finishHomeEditing(){if(saveHome())setHomeEditing(false);}
// End home save transport.
function homeStatus(message){document.getElementById('home-status').textContent=message;}
const homeStyle=document.createElement('style');homeStyle.textContent=`
main.dashboard{display:grid!important;grid-template-columns:repeat(12,minmax(0,1fr))!important;gap:18px!important;max-width:1320px;margin:30px auto!important;padding:0 4vw!important;text-align:left!important}.home-widget{grid-column:span var(--span,12);min-width:0;position:relative;align-self:start}.home-widget[hidden]{display:none!important}.home-widget .clock,.home-widget .date{display:block!important}.home-widget .clock{margin:0}.home-widget #greeting,.home-widget .lead{display:block!important;margin:0;max-width:none}.home-widget .eyebrow{display:none}.home-widget .header-actions{display:flex!important;justify-content:flex-end;min-height:38px}.home-widget .workspace{display:block!important;margin:0}.home-widget .search-label{margin:0 0 10px}.home-widget .brand{min-height:38px}.home-widget .note,.home-widget .shortcut-hint{display:none}.home-widget .shortcuts{display:grid!important;grid-template-columns:repeat(auto-fill,minmax(min(100%,145px),1fr))}.home-widget .shortcut{position:relative;display:flex;min-height:72px;padding:14px;overflow:hidden}.home-widget .shortcut img{width:28px;height:28px;object-fit:contain}.tile-wrap{min-width:0;position:relative}.tile-wrap.drag-target{outline:2px solid var(--accent);border-radius:16px}.tile-wrap[draggable=true]{cursor:grab}.tile-edit{position:absolute;right:5px;top:4px;border:0;border-radius:6px;background:var(--bg);color:var(--muted);cursor:pointer}.add-tile{width:100%;min-height:72px;border:1px dashed var(--line);border-radius:16px;background:transparent;color:var(--accent);cursor:pointer;font:inherit}.add-tile strong{font-size:24px;margin-right:8px}.widget-tools{display:none;gap:6px;align-items:center;margin-bottom:10px}.home-editing .widget-tools{display:flex}.home-editing .home-widget{outline:1px dashed var(--accent);outline-offset:7px;border-radius:10px;min-height:70px}.home-editing .home-widget.selected{outline:2px solid var(--accent)}.widget-tools button{border:0;border-radius:5px;background:var(--surface);color:var(--text);padding:4px 7px;cursor:grab;font:11px Segoe UI}.widget-resize{display:none;position:absolute;right:-7px;bottom:-7px;width:24px;height:24px;touch-action:none;border:0;border-radius:4px;background:var(--accent);cursor:ew-resize}.home-editing .widget-resize{display:block}.home-editing{padding-bottom:240px}#home-editor{position:fixed;bottom:12px;left:50%;transform:translateX(-50%);width:min(1000px,calc(100% - 24px));max-height:44vh;overflow:auto;z-index:20;background:var(--surface);border:1px solid var(--line);border-radius:16px;padding:18px;box-shadow:0 12px 40px #0006}#home-editor[hidden],#tile-dialog[hidden]{display:none!important}.home-editor-row{display:flex;align-items:center;gap:12px;flex-wrap:wrap;margin-bottom:12px}.home-editor-row label{font-size:12px;display:flex;align-items:center;gap:7px}#home-editor input[type=text]{width:190px}#home-editor input,#home-editor select,#tile-dialog input,#tile-dialog select{font:inherit;padding:8px;border:1px solid var(--line);border-radius:7px;background:var(--bg);color:var(--text)}#home-editor button,#tile-dialog button,#home-edit-toggle{font:inherit;border:1px solid var(--line);background:var(--surface);color:var(--text);border-radius:9px;padding:9px 12px;cursor:pointer}#home-status{font-size:12px;color:var(--muted);margin:4px 0}#tile-dialog{position:fixed;inset:0;margin:auto;width:min(450px,calc(100vw - 24px));height:max-content;max-height:90vh;overflow:auto;z-index:30;background:var(--surface);color:var(--text);border:1px solid var(--line);border-radius:18px;padding:24px;box-shadow:0 0 0 100vmax #0009}#tile-dialog label{display:block;margin:14px 0 6px}#tile-dialog input,#tile-dialog select{width:100%}.tile-dialog-actions{display:flex;gap:8px;margin-top:18px}footer{align-items:center;flex-wrap:wrap}#home-widgets{gap:12px}#home-widgets label{white-space:nowrap}@media(max-width:760px){main.dashboard{grid-template-columns:1fr!important;margin-top:20px!important}.home-widget{grid-column:1/-1!important}.home-widget .header-actions{justify-content:flex-start}.home-widget .header-actions>a:first-child{display:block}.widget-resize{display:none!important}.home-editor-row{gap:8px}#home-editor{padding:12px}.home-editing{padding-bottom:320px}}

/* Keep content inside even a three-column widget and short/narrow windows. */
.home-widget #greeting,.home-widget .lead,.home-widget .date,.home-widget .search-label{overflow-wrap:anywhere;min-width:0}
.home-widget[data-widget=clock]{container-type:inline-size}
.home-widget .clock{font-size:clamp(22px,16cqw,88px);letter-spacing:-.05em;white-space:nowrap;line-height:1.15}
.home-widget .brand,.home-widget .header-actions,.home-widget .section-heading{flex-wrap:wrap;gap:8px;min-width:0}
.home-widget .section-heading span{overflow-wrap:anywhere}
.widget-tools button{max-width:100%;overflow-wrap:anywhere}
.add-tile:disabled{opacity:.55;cursor:not-allowed}
.home-widget .shortcut-label{min-width:0}
/* Split panes at the minimum window height must still expose a complete
   control when a multi-line localized status is displayed. */
html{--home-editor-max-height:max(44vh,min(70vh,180px))}
html:has(body.home-editing){scroll-padding-bottom:calc(var(--home-editor-max-height) + 24px)}
.home-editing{padding-bottom:calc(var(--home-editor-max-height) + 36px)}
#home-editor{display:flex;flex-direction:column;overflow:hidden;max-height:var(--home-editor-max-height)}
#home-editor-content{min-height:0;overflow:auto;overscroll-behavior:contain;padding:4px}
#home-editor .home-editor-row>*{min-width:0;max-width:100%}
#home-editor .home-editor-row label{flex-wrap:wrap;overflow-wrap:anywhere}
#home-editor input[type=text]{min-width:0;width:min(190px,100%);max-width:100%}
#home-editor input[type=range],#home-editor select{min-width:0;max-width:100%}
#home-editor button{white-space:normal;overflow-wrap:anywhere}
#home-editor button:disabled{opacity:.55;cursor:not-allowed}
#home-status{flex:0 0 auto;overflow-wrap:anywhere;margin:4px;line-height:1.35}
#tile-dialog{padding:clamp(12px,4vw,24px);overscroll-behavior:contain}
#tile-dialog h2{margin-top:0;overflow-wrap:anywhere}
#tile-dialog input,#tile-dialog select{min-width:0;max-width:100%}
#tile-dialog .tile-dialog-actions{flex-wrap:wrap}
#tile-dialog button{white-space:normal;max-width:100%;overflow-wrap:anywhere}
#tile-dialog button:disabled{opacity:.55;cursor:not-allowed}
#tile-dialog :is(input,select,button){scroll-margin:8px}
@media(max-width:760px){.home-widget .clock{font-size:clamp(22px,16cqw,56px)}}
`;document.head.append(homeStyle);
const main=document.querySelector('main'),oldHeader=document.querySelector('header');
const nodes={logo:[document.querySelector('.brand')],services:[document.querySelector('.header-actions')],clock:[document.getElementById('clock')],date:[document.getElementById('date')],title:[document.querySelector('.eyebrow'),document.getElementById('greeting')],subtitle:[document.querySelector('.lead')],search:[document.querySelector('.search-label'),document.getElementById('search'),document.getElementById('home-suggestions')],sites:[document.querySelector('.workspace')]};
const widgetNodes={};for(const [id,content]of Object.entries(nodes)){const widget=document.createElement('section');widget.className='home-widget';widget.dataset.widget=id;const tools=document.createElement('div');tools.className='widget-tools';const handle=document.createElement('button');handle.type='button';handle.textContent='↕ '+homeLabels[id];handle.draggable=true;handle.setAttribute('aria-label','Переместить: '+homeLabels[id]);handle.ondragstart=e=>{homeDrag=id;e.dataTransfer.setData('text/plain','widget:'+id);};handle.ondragend=()=>{homeDrag=null;};handle.onclick=()=>selectHomeWidget(id);tools.append(handle);widget.append(tools,...content.filter(Boolean));const resize=document.createElement('button');resize.className='widget-resize';resize.setAttribute('aria-label','Изменить ширину: '+homeLabels[id]);resize.onclick=e=>{if(homeEditing&&e.detail===0){selectHomeWidget(id);document.getElementById('home-span').focus();}};resize.onpointerdown=e=>{if(!homeEditing)return;e.preventDefault();selectHomeWidget(id);homeUndo.push(cloneHome(homeState));if(homeUndo.length>20)homeUndo.shift();const start=e.clientX,widget=homeState.widgets.find(w=>w.id===id),initial=widget.span,unit=main.clientWidth/12;resize.setPointerCapture(e.pointerId);resize.onpointermove=move=>{const span=Math.max(3,Math.min(12,Math.round(initial+(move.clientX-start)/Math.max(1,unit))));if(span!==widget.span){widget.span=span;applyHomeLayout();}};resize.onlostpointercapture=()=>{resize.onpointermove=null;resize.onlostpointercapture=null;applyHomeLayout();homeStatus('Ширина изменена. Нажмите «Сохранить».');};};widget.append(resize);
widget.addEventListener('dragstart',event=>{
  if(event.target!==widget||!homeEditing)return;
  homeDrag=id;event.dataTransfer.setData('text/plain','widget:'+id);
});
widget.addEventListener('dragend',()=>{homeDrag=null;});
widget.ondragover=e=>{if(homeEditing&&homeDrag)e.preventDefault();};widget.ondrop=e=>{if(!homeEditing||!homeDrag)return;e.preventDefault();const from=homeDrag;homeDrag=null;if(from===id)return;changeHome(()=>{const items=homeState.widgets,target=items.findIndex(w=>w.id===id),[item]=items.splice(items.findIndex(w=>w.id===from),1);items.splice(target,0,item);});};widgetNodes[id]=widget;}
main.replaceChildren();main.classList.add('dashboard');oldHeader?.remove();
const editToggle=document.createElement('button');editToggle.id='home-edit-toggle';editToggle.textContent='Настроить страницу';editToggle.setAttribute('aria-controls','home-editor');editToggle.setAttribute('aria-expanded','false');document.querySelector('footer').append(editToggle);
const editor=document.createElement('aside');editor.id='home-editor';editor.hidden=true;editor.setAttribute('aria-label','Редактор главной страницы');editor.innerHTML=`<div id="home-editor-content"><div class="home-editor-row"><strong>Ваше пространство</strong><button id="home-undo">Отменить изменение</button><button id="home-reset">Стандартная сетка</button><button id="home-discard" title="Отказ от черновика не отменяет уже отправленные сохранения.">Отказаться от черновика</button><button id="home-save">Сохранить</button><button id="home-edit-close">Готово</button></div><div id="home-widgets" class="home-editor-row"></div><div class="home-editor-row"><label>Выбранный блок <select id="home-selected"></select></label><label>Ширина <input id="home-span" type="range" min="3" max="12" step="1"></label><button id="home-move-up">Раньше</button><button id="home-move-down">Позже</button><label>Заголовок <input id="home-title" type="text" maxlength="120" placeholder="Новая вкладка"></label><label>Подпись <input id="home-subtitle" type="text" maxlength="240"></label></div></div><p id="home-status" role="status">Перетаскивайте блоки за заголовок ↕. Сетка не допускает перекрытий.</p>`;document.body.append(editor);
const tileDialog=document.createElement('section');tileDialog.id='tile-dialog';tileDialog.hidden=true;tileDialog.setAttribute('role','dialog');tileDialog.setAttribute('aria-modal','true');tileDialog.setAttribute('aria-labelledby','tile-dialog-title');tileDialog.innerHTML=`<h2 id="tile-dialog-title">Быстрый сайт</h2><label for="tile-bookmark">Выбрать из закладок</label><select id="tile-bookmark"><option value="">Ввести вручную</option></select><label for="tile-title">Название</label><input id="tile-title" maxlength="80"><label for="tile-url">Адрес сайта</label><input id="tile-url" type="url" maxlength="2048" placeholder="https://example.com"><p id="tile-error" role="alert"></p><div class="tile-dialog-actions"><button id="tile-save">Сохранить</button><button id="tile-delete">Удалить</button><button id="tile-cancel">Отмена</button></div>`;document.body.append(tileDialog);
function fillBookmarkChoices(){
  const select=document.getElementById('tile-bookmark');
  if(select.options.length>1)return;
  for(const [i,b]of homeBookmarks.entries())select.add(new Option(b.title||b.url,String(i)));
}
function applyHomeLayout(){
  let next=main.firstElementChild;
  for(const item of homeState.widgets){
    const widget=widgetNodes[item.id];
    if(!widget)continue;
    widget.hidden=item.hidden;
    widget.draggable=homeEditing;
    if(widget.style.getPropertyValue('--span')!==String(item.span))widget.style.setProperty('--span',item.span);
    widget.classList.toggle('selected',item.id===homeSelected&&homeEditing);
    if(widget!==next)main.insertBefore(widget,next);
    next=widget.nextElementSibling;
  }
  const subtitle=document.querySelector('.lead');
  if(subtitle.textContent!==homeState.subtitle_text)subtitle.textContent=homeState.subtitle_text;
  document.getElementById('home-span').value=homeState.widgets.find(w=>w.id===homeSelected)?.span||12;
  document.getElementById('home-undo').disabled=!homeUndo.length;
  updateDiscardButton();
  const clockMode=homeState.widgets.filter(item=>['clock','date','title'].includes(item.id)&&!item.hidden)
    .map(item=>item.id).sort().join(',')+'\n'+homeState.title_text;
  if(clockMode!==lastClockMode){
    lastClockMode=clockMode;
    window.scheduleHomeClock?.();
  }
}
let lastClockMode='';
const widgetControls=new Map();
function renderHomeControls(syncFocusedText=false){
  editToggle.setAttribute('aria-expanded',String(homeEditing));
  const visibility=document.getElementById('home-widgets');
  const select=document.getElementById('home-selected');
  let nextLabel=visibility.firstElementChild;
  let nextOption=select.firstElementChild;
  for(const widget of homeState.widgets){
    let control=widgetControls.get(widget.id);
    if(!control){
      const label=document.createElement('label');
      const check=document.createElement('input');
      check.type='checkbox';
      check.onchange=()=>changeHome(()=>{
        const live=homeState.widgets.find(item=>item.id===widget.id);
        if(live)live.hidden=!check.checked;
      });
      label.append(check,document.createTextNode(homeLabels[widget.id]));
      const option=new Option(homeLabels[widget.id],widget.id);
      control={label,check,option};
      widgetControls.set(widget.id,control);
    }
    control.check.checked=!widget.hidden;
    if(control.label!==nextLabel)visibility.insertBefore(control.label,nextLabel);
    if(control.option!==nextOption)select.insertBefore(control.option,nextOption);
    nextLabel=control.label.nextElementSibling;
    nextOption=control.option.nextElementSibling;
  }
  select.value=homeSelected;
  for(const [id,value] of [['home-title',homeState.title_text],['home-subtitle',homeState.subtitle_text]]){
    const input=document.getElementById(id);
    if((syncFocusedText||document.activeElement!==input)&&input.value!==value)input.value=value;
  }
}
function selectHomeWidget(id){homeSelected=id;document.getElementById('home-selected').value=id;applyHomeLayout();}
function changeHome(fn){homeUndo.push(cloneHome(homeState));if(homeUndo.length>20)homeUndo.shift();fn();applyHomeLayout();renderHomeControls();homeStatus('Есть изменения. Нажмите «Сохранить».');}
// Text fields commit on change/blur to keep Undo at one entry per edit.
function pendingHomeText(){
  const input=document.activeElement;
  return (input?.id==='home-title'&&input.value!==homeState.title_text)
    ||(input?.id==='home-subtitle'&&input.value!==homeState.subtitle_text);
}
for(const id of ['home-title','home-subtitle'])document.getElementById(id).oninput=updateDiscardButton;
function updateDiscardButton(){
  document.getElementById('home-discard').disabled=!pendingHomeText()&&sameHome(homeState,homeSynced);
}
function discardHomeDraft(){
  homeState=cloneHome(homeSynced);
  homeUndo=[];
  renderHomeTiles();setHomeEditing(false);
  homeStatus('Черновик отброшен.');
  editToggle.focus();
}
window.homeSync=(value,persisted=false)=>{
  // Opening or focusing the editor is not itself a draft. Follow a peer
  // save unless a local edit (including an uncommitted field/drag) exists.
  const follow=!homeEditing||(!pendingHomeText()&&!homeDrag&&!tileDrag
    &&!document.querySelector('.widget-resize:active,#home-span:active')&&sameHome(homeState,homeSynced));
  homeSynced=cloneHome(value);
  if(follow&&!sameHome(value,homeState)){
    rebaseOpenTile(value.tiles);
    homeState=cloneHome(value);
    // Undo snapshots from a replaced dashboard cannot safely undo a peer's
    // authoritative changes. A matching save acknowledgement keeps Undo.
    homeUndo=[];
    applyHomeLayout();renderHomeTiles();renderHomeControls(true);
    if(!tileDialog.hidden)updateTileDialogGuard();
  }
  updateDiscardButton();
  // Acknowledging a previous save or a different window must not claim that
  // a newer, still diverging draft was saved.
  homeStatus(homeEditing&&(pendingHomeText()||!sameHome(value,homeState))
    ?'Черновик отличается от состояния профиля. Сохраните или отмените несохранённые изменения.'
    :persisted?'Сохранено в локальном профиле.':'Применено в текущем окне.');
};
function createTileRow(tile,nav){
  const wrap=document.createElement('div');
  wrap.className='tile-wrap';
  wrap.draggable=true;
  wrap.ondragstart=event=>{
    tileDrag=wrap.tile;
    event.dataTransfer.effectAllowed='move';
    event.dataTransfer.setData('application/x-literust-tile',String(wrap.tileIndex));
  };
  wrap.ondragend=()=>{tileDrag=null;wrap.classList.remove('drag-target');};
  wrap.ondragover=event=>{
    if(!tileDrag||tileDrag===wrap.tile)return;
    event.preventDefault();
    event.stopPropagation();
    event.dataTransfer.dropEffect='move';
    wrap.classList.add('drag-target');
  };
  wrap.ondragleave=event=>{
    if(!wrap.contains(event.relatedTarget))wrap.classList.remove('drag-target');
  };
  wrap.ondrop=event=>{
    if(!tileDrag)return;
    event.preventDefault();
    event.stopPropagation();
    wrap.classList.remove('drag-target');
    const from=homeState.tiles.indexOf(tileDrag);
    tileDrag=null;
    if(from>=0&&from!==wrap.tileIndex)moveTile(from,wrap.tileIndex);
  };
  const link=document.createElement('a');
  link.className='shortcut';
  link.draggable=false;
  link.href=tile.url;
  link.title=tile.title;
  link.setAttribute('aria-keyshortcuts','Shift+ArrowLeft Shift+ArrowRight');
  link.onkeydown=event=>{
    if(!event.shiftKey||!['ArrowLeft','ArrowRight'].includes(event.key))return;
    const from=wrap.tileIndex;
    const to=from+(event.key==='ArrowLeft'?-1:1);
    if(to<0||to>=homeState.tiles.length)return;
    event.preventDefault();
    moveTile(from,to);
    nav.children[to]?.querySelector('a').focus();
  };
  const icon=document.createElement('span');
  icon.className='shortcut-icon';
  icon.textContent=Array.from(tile.title)[0]||'L';
  let image=homeIcons['site:'+tile.url];
  if(!image){
    try{
      const url=new URL(tile.url);
      if(url.protocol==='https:')image=url.origin+'/favicon.ico';
    }catch{}
  }
  if(image){
    const img=document.createElement('img');
    img.alt='';
    img.draggable=false;
    img.loading='lazy';
    img.referrerPolicy='no-referrer';
    img.onerror=()=>img.remove();
    img.onload=()=>icon.replaceChildren(img);
    img.src=image;
    icon.append(img);
  }
  const label=document.createElement('span');
  label.className='shortcut-label';
  label.textContent=tile.title;
  link.append(icon,label);
  const edit=document.createElement('button');
  edit.className='tile-edit';
  edit.textContent='⋯';
  edit.setAttribute('aria-label','Изменить '+tile.title);
  edit.onclick=()=>openTile(wrap.tileIndex,edit);
  wrap.append(link,edit);
  return wrap;
}
let tilesInitialized=false;
function renderHomeTiles(){
  const nav=document.querySelector('.shortcuts');
  if(!tilesInitialized){tilesInitialized=true;nav.replaceChildren();}
  const previous=new Map(Array.from(nav.querySelectorAll('.tile-wrap'),row=>[row.tileKey,row]));
  const occurrences=new Map();
  let next=nav.firstElementChild;
  for(const [index,tile] of homeState.tiles.entries()){
    const base=JSON.stringify([tile.url,tile.title]);
    const occurrence=occurrences.get(base)||0;
    occurrences.set(base,occurrence+1);
    const key=base+':'+occurrence;
    const row=previous.get(key)||createTileRow(tile,nav);
    previous.delete(key);
    row.tileKey=key;
    row.tileIndex=index;
    row.tile=tile;
    if(row!==next)nav.insertBefore(row,next);
    next=row.nextElementSibling;
  }
  for(const row of previous.values())row.remove();
  let plus=document.getElementById('add-quick-site');
  if(!plus){
    plus=document.createElement('button');
    plus.className='add-tile';
    plus.id='add-quick-site';
    plus.textContent='+ Добавить сайт';
    plus.onclick=()=>openTile(-1,plus);
    nav.append(plus);
  }
  plus.disabled=homeState.tiles.length>=24;
}
function moveTile(from,to){
  changeHome(()=>{
    const [tile]=homeState.tiles.splice(from,1);
    homeState.tiles.splice(to,0,tile);
  });
  renderHomeTiles();
  if(!homeEditing)saveHome();
}
// The dashboard has no persistent tile IDs. Keep a standalone draft open
// during peer syncs, rebasing only an unchanged, unambiguous edited tile.
function rebaseOpenTile(tiles){
  if(tileDialog.hidden||tileEditing<0||tileConflict||sameHome(homeState.tiles,tiles))return;
  const previous=homeState.tiles[tileEditing];
  const matches=tile=>previous&&tile.title===previous.title&&tile.url===previous.url;
  if(homeState.tiles.filter(matches).length===1&&tiles.filter(matches).length===1){
    tileEditing=tiles.findIndex(matches);
  }else{
    tileConflict=true;
  }
}
function updateTileDialogGuard(){
  const blocked=tileConflict?'Быстрый сайт изменён или удалён в другой вкладке. Закройте окно и откройте его снова.':
    tileEditing<0&&homeState.tiles.length>=24?'Достигнут лимит в 24 быстрых сайта.':'';
  const save=document.getElementById('tile-save'),remove=document.getElementById('tile-delete');
  const error=document.getElementById('tile-error'),active=document.activeElement;
  save.disabled=Boolean(blocked);remove.disabled=tileConflict;
  if(blocked)error.textContent=blocked;
  else if(tileGuardMessage&&error.textContent===tileGuardMessage)error.textContent='';
  tileGuardMessage=blocked;
  if((active===save&&save.disabled)||(active===remove&&remove.disabled))document.getElementById('tile-cancel').focus();
  return !blocked;
}
function openTile(index,trigger=document.activeElement){
  if(!tileDialog.hidden)return;
  fillBookmarkChoices();tileEditing=index;tileTrigger=trigger;tileConflict=false;tileGuardMessage='';
  tileDialog.hidden=false;
  // aria-modal describes the dialog; inert actually prevents interacting
  // with controls behind it, including with a pointer or a screen reader.
  main.inert=true;document.querySelector('footer').inert=true;editor.inert=true;
  const tile=homeState.tiles[index];
  document.getElementById('tile-title').value=tile?.title||'';
  document.getElementById('tile-url').value=tile?.url||'';
  document.getElementById('tile-bookmark').value='';
  document.getElementById('tile-error').textContent='';
  document.getElementById('tile-delete').hidden=index<0;
  updateTileDialogGuard();
  tileDialog.scrollTop=0;document.getElementById('tile-title').focus();
}
function closeTile(){
  if(tileDialog.hidden)return;
  tileDialog.hidden=true;main.inert=false;document.querySelector('footer').inert=false;editor.inert=false;
  const plus=document.getElementById('add-quick-site');
  const nextTile=document.querySelectorAll('.tile-edit')[Math.max(0,tileEditing<0?homeState.tiles.length-1:Math.min(tileEditing,homeState.tiles.length-1))];
  const target=tileTrigger?.isConnected&&!tileTrigger.disabled&&tileTrigger.matches('button,a')?tileTrigger:
    (tileEditing>=0&&nextTile?nextTile:!plus.disabled?plus:nextTile||editToggle);
  tileTrigger=null;tileEditing=-1;tileConflict=false;tileGuardMessage='';target?.focus();
}
document.getElementById('tile-bookmark').onchange=e=>{const b=homeBookmarks[Number(e.target.value)];if(e.target.value!==''&&b){document.getElementById('tile-title').value=Array.from(b.title||b.url).slice(0,80).join('');document.getElementById('tile-url').value=b.url;}};
document.getElementById('tile-save').onclick=()=>{if(!updateTileDialogGuard())return;const title=document.getElementById('tile-title').value.trim(),input=document.getElementById('tile-url').value.trim();if(!title||Array.from(title).length>80){document.getElementById('tile-error').textContent='Название должно содержать от 1 до 80 символов.';return;}let url;try{url=new URL(input.includes('://')?input:'https://'+input);if(!['http:','https:'].includes(url.protocol)||url.username||url.password||url.href.length>2048||!title)throw Error();}catch{document.getElementById('tile-error').textContent='Введите название и HTTP(S)-адрес без логина и пароля.';return;}changeHome(()=>{const tile={title,url:url.href};if(tileEditing<0)homeState.tiles.push(tile);else homeState.tiles[tileEditing]=tile;});renderHomeTiles();if(!homeEditing)saveHome();closeTile();};
document.getElementById('tile-delete').onclick=()=>{if(tileEditing<0||!updateTileDialogGuard())return;changeHome(()=>homeState.tiles.splice(tileEditing,1));renderHomeTiles();if(!homeEditing)saveHome();closeTile();};document.getElementById('tile-cancel').onclick=closeTile;
editToggle.onclick=()=>{
  if(homeEditing&&!sameHome(homeState,homeSynced)){
    // Only the explicit Done/Save or Discard action may resolve an unsent
    // draft. Collapsing it here would expose it to a later profile sync.
    homeStatus('Есть изменения. Нажмите «Сохранить».');
    document.getElementById('home-save').focus();
    return;
  }
  setHomeEditing(!homeEditing);
  if(homeEditing)document.getElementById('home-save').focus();
};document.getElementById('home-discard').onclick=discardHomeDraft;document.getElementById('home-edit-close').onclick=()=>{finishHomeEditing();if(!homeEditing)editToggle.focus();};document.getElementById('home-save').onclick=saveHome;
document.getElementById('home-undo').onclick=()=>{if(homeUndo.length){homeState=homeUndo.pop();applyHomeLayout();renderHomeControls();renderHomeTiles();homeStatus('Последнее изменение отменено. Сохраните результат.');}};
document.getElementById('home-reset').onclick=()=>changeHome(()=>{homeState.widgets=Object.keys(homeLabels).map(id=>({id,span:['logo','services','clock','date'].includes(id)?6:id==='search'?7:id==='sites'?5:12,hidden:false}));homeState.title_text='';homeState.subtitle_text='Начните с вопроса. Продолжите открытием.';tick();});
document.getElementById('home-selected').onchange=e=>selectHomeWidget(e.target.value);
document.getElementById('home-span').onchange=e=>changeHome(()=>homeState.widgets.find(w=>w.id===homeSelected).span=Number(e.target.value));
for(const [id,delta]of [['home-move-up',-1],['home-move-down',1]])document.getElementById(id).onclick=()=>changeHome(()=>{const items=homeState.widgets,index=items.findIndex(w=>w.id===homeSelected),to=index+delta;if(to>=0&&to<items.length)[items[index],items[to]]=[items[to],items[index]];});
document.getElementById('home-title').onchange=e=>changeHome(()=>{homeState.title_text=e.target.value;tick();});document.getElementById('home-subtitle').onchange=e=>changeHome(()=>homeState.subtitle_text=e.target.value);
window.addEventListener('keydown',e=>{if(!tileDialog.hidden){if(e.key==='Escape'){e.preventDefault();closeTile();}if(e.key==='Tab'){const items=[...tileDialog.querySelectorAll('input,select,button')].filter(el=>!el.hidden&&!el.disabled);if(e.shiftKey&&document.activeElement===items[0]){e.preventDefault();items.at(-1).focus();}else if(!e.shiftKey&&document.activeElement===items.at(-1)){e.preventDefault();items[0].focus();}}}});
applyHomeLayout();renderHomeControls();renderHomeTiles();

const homeQuery=document.getElementById('q'),homeMatches=document.getElementById('home-suggestions');
let selectedSite=-1,homeRequest=0,homeTimer,homeRows=[],homeCompletion=null,sentHomeRequest=null;
function clearHomeMatches(){
  clearTimeout(homeTimer);
  if(sentHomeRequest!==null){
    const request=sentHomeRequest;sentHomeRequest=null;
    window.homeSend({action:'cancel_home_suggest',request});
  }
  homeCompletion=null;
  homeRequest=(homeRequest+1)>>>0;
  homeMatches.replaceChildren();homeMatches.hidden=true;selectedSite=-1;homeRows=[];
  homeQuery.setAttribute('aria-expanded','false');homeQuery.removeAttribute('aria-activedescendant');
}
function requestHomeMatches(immediate=false){
  clearHomeMatches();
  const query=homeQuery.value,request=homeRequest;
  const ask=()=>{
    if(request===homeRequest&&document.activeElement===homeQuery&&query===homeQuery.value&&query.length<=512){
      if(window.homeSend({action:'home_suggest',query,request})!==false)sentHomeRequest=request;
    }
  };
  if(immediate)ask();else homeTimer=setTimeout(ask,220);
}
function pickHomeMatch(item){
  clearHomeMatches();
  if(item.action.kind==='search')window.homeSend({action:'home_search',query:item.action.query});
  else if(item.action.kind==='visit')window.homeSend({action:'navigate',value:item.action.url});
}
window.showSuggestions=(query,items,request,online=false)=>{
  if(request!==homeRequest||homeQuery.value!==query||document.activeElement!==homeQuery||(online&&selectedSite>=0))return;
  selectedSite=-1;
  homeRows=items.filter(item=>['visit','search'].includes(item.action.kind)).slice(0,6);
  homeMatches.replaceChildren(...homeRows.map((item,index)=>{
    const result=document.createElement('button');
    result.type='button';result.id='home-option-'+index;result.tabIndex=-1;
    result.setAttribute('role','option');result.setAttribute('aria-selected','false');
    const icon=document.createElement('span');
    icon.setAttribute('aria-hidden','true');icon.innerHTML=window.liteIcon(item.action.kind==='search'?'search':'globe');
    const content=document.createElement('span');
    content.textContent=item.title;result.title=item.detail||item.title;
    const label=document.createElement('small');
    label.textContent=item.action.kind==='search'?item.label+' · '+item.detail:item.label;
    result.append(icon,content,label);
    result.onmousedown=event=>event.preventDefault();
    result.onclick=()=>pickHomeMatch(item);
    return result;
  }));
  homeMatches.hidden=!homeRows.length;
  homeQuery.setAttribute('aria-expanded',String(!homeMatches.hidden));
};
homeQuery.oninput=e=>{
  homeCompletion=null;
  if(e.isComposing)clearHomeMatches();else requestHomeMatches();
};
homeQuery.addEventListener('compositionstart',clearHomeMatches);
homeQuery.addEventListener('compositionend',()=>requestHomeMatches());
homeQuery.onclick=()=>{if(!homeQuery.value&&homeMatches.hidden)requestHomeMatches(true);};
const homeSubmit=document.querySelector('#search button[type=submit]');
homeQuery.onblur=event=>{
  // Preserve an accepted completion only when focus moves to its own submit button.
  const accepted=event.relatedTarget===homeSubmit?homeCompletion:null;
  clearHomeMatches();homeCompletion=accepted;
};
homeSubmit.onblur=()=>{homeCompletion=null;};
document.getElementById('search').onsubmit=e=>{
  e.preventDefault();
  if(homeCompletion?.completion===homeQuery.value){
    pickHomeMatch(homeCompletion);
    return;
  }
  clearHomeMatches();
  const q=homeQuery.value.trim();
  if(q)window.homeSend({action:'navigate',value:q});
};
homeQuery.onkeydown=e=>{
  if(e.isComposing||e.ctrlKey||e.metaKey||e.altKey)return;
  const count=homeRows.length;
  if(e.key==='Escape'){e.preventDefault();clearHomeMatches();return;}
  if(!count){
    if(e.key==='ArrowDown'){e.preventDefault();requestHomeMatches(true);}
    return;
  }
  if(e.key==='Enter'&&selectedSite>=0){e.preventDefault();pickHomeMatch(homeRows[selectedSite]);}
  if(e.key==='Tab'&&!e.shiftKey&&selectedSite>=0){
    e.preventDefault();
    const accepted=homeRows[selectedSite];
    clearHomeMatches();homeCompletion=accepted;
    homeQuery.value=accepted.completion;
  }
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
    e.preventDefault();
    selectedSite=selectedSite<0?(e.key==='ArrowDown'?0:count-1):(selectedSite+(e.key==='ArrowDown'?1:count-1))%count;
    [...homeMatches.children].forEach((option,i)=>option.setAttribute('aria-selected',String(i===selectedSite)));
    const active=homeMatches.children[selectedSite];
    homeQuery.setAttribute('aria-activedescendant',active.id);
    active.scrollIntoView({block:'nearest'});
  }
};

// Called only for hidden LiteRust start pages. A missing or incomplete reply
// keeps the view alive, as do a draft, the undo stack, and a scrolled page.
// Read only the editor's mode flags here, not form contents or hidden DOM.
window.windowCloseHome=()=>homeEditing||!tileDialog.hidden||!!homeUndo.length||window.__liteRustCloseActivity?.()==='edited'?'edited':'clean';
window.canReleaseHome=()=>document.readyState==='complete'
  &&homeQuery.value===''&&!homeEditing&&!homeUndo.length
  // Closing a post-Undo save can leave an empty Undo stack before host ack.
  &&sameHome(homeState,homeSynced)
  &&tileDialog.hidden&&!homeDrag&&!tileDrag
  &&window.scrollX===0&&window.scrollY===0;
