// Trusted toolbar-only factory; never install in a page. A host snapshot is
// authoritative: this control neither starts capture nor guesses that a sent
// request succeeded. Call render on every native Split/UI state update.
((container, send) => {
  'use strict';
  const style=document.createElement('style');
  style.textContent='@media(max-width:500px){.split-actions[data-heading-tools=available]{gap:2px}.split-actions[data-heading-tools=available] #split-axis{max-width:24vw}.split-actions[data-heading-tools=available] #split-ratio{width:11vw;min-width:34px}}';
  document.head.appendChild(style);
  const make = (tag,name) => {
    const el = document.createElement(tag); el.dataset[name]='';
    container.appendChild(el); return el;
  };
  const toggle = make('button','syncToggle'), align = make('button','syncAlign');
  const info = make('span','syncInfo');
  toggle.type=align.type='button';
  toggle.hidden=align.hidden=info.hidden=true;
  info.className='sr-only'; info.setAttribute('role','status');
  info.setAttribute('aria-live','polite');
  toggle.textContent='§↔'; align.textContent='⇥';
  let revision=null,status='unavailable';
  const strings={
    ru:{toggle:'Связать заголовки в двух панелях',align:'Совместить панели по текущему заголовку',
      off:'Связь выключена.',on:'Панели совмещаются вручную. Нажмите «Совместить» у нужного заголовка.',
      changed:'Документ изменился. Связь остановлена.',unsupported:'Заголовки страницы недоступны. Связь остановлена.',
      missing:'Совпадающий заголовок не найден. Связь остановлена.',ambiguous:'Найдено несколько совпадений. Связь остановлена.'},
    en:{toggle:'Link headings in Split View',align:'Align panes to the current heading',
      off:'Linking is off.',on:'Manual alignment is on. Choose Align at the heading you want to match.',
      changed:'The document changed. Linking stopped.',unsupported:'Headings unavailable. Linking stopped.',
      missing:'No matching heading. Linking stopped.',ambiguous:'Multiple matching headings. Linking stopped.'}
  };
  function listen(element,cmd) {
    let pressed=null;
    element.addEventListener('pointerdown',()=>{pressed=revision});
    element.addEventListener('pointercancel',()=>{pressed=null});
    element.addEventListener('keydown',e=>{
      if ((e.key===' '||e.key==='Enter')&&!e.repeat) pressed=revision;
    });
    element.addEventListener('click',event=>{
      const original=pressed; pressed=null;
      if (!event.isTrusted || !revision || element.hidden ||
          element.closest('[hidden]') || (original!==null && original!==revision)) return;
      send({action:'heading_sync',operation:cmd()});
    });
  }
  listen(toggle,()=>({kind:'set',revision,enabled:status!=='on'}));
  listen(align,()=>({kind:'align',revision}));
  return Object.freeze({render(state){
    // Same toolbar document, monotone u64 versions expressed as decimal text.
    if (!state || typeof state.revision!=='string' ||
        !/^(0|[1-9][0-9]{0,19})$/.test(state.revision)) {
      status='unavailable'; delete container.dataset.headingTools; toggle.hidden=align.hidden=info.hidden=true; return;
    }
    if (revision!==null && BigInt(state.revision)<BigInt(revision)) return;
    revision=state.revision;
    const s=document.documentElement.lang==='en'?strings.en:strings.ru;
    status=Object.hasOwn(s,state.status)&&!['align','toggle'].includes(state.status)?state.status:'unavailable';
    if (status==='unavailable') { delete container.dataset.headingTools; toggle.hidden=align.hidden=info.hidden=true; info.textContent='';return; }
    container.dataset.headingTools='available';
    if (status!=='on' && document.activeElement===align) toggle.focus();
    toggle.hidden=info.hidden=false;
    align.hidden=status!=='on';
    toggle.setAttribute('aria-label',s.toggle); toggle.setAttribute('aria-pressed',String(status==='on'));
    toggle.title=s.toggle+'. '+s[status];
    // Compact marks keep both actions visible on the existing narrow toolbar.
    toggle.textContent=status==='on'?'§✓':status==='off'?'§↔':'§!';
    align.setAttribute('aria-label',s.align); align.title=s.align;
    if (info.textContent!==s[status]) info.textContent=s[status];
  }});
})
