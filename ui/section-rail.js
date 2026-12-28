// Trusted toolbar only. The section input replaces, rather than covers, the two
// address fields while open. No listening on the document or a website.
((section,send)=>{
  'use strict';
  const actions=section.querySelector('.split-actions'), addresses=section.querySelector('.split-addresses');
  const add=(tag,where,key)=>{const n=document.createElement(tag);n.dataset[key]='';where.appendChild(n);return n};
  const toggle=add('button',actions,'sectionToggle'),row=add('div',section,'sectionRow'),
    prev=add('button',row,'sectionPrevious'),pad=add('div',row,'sectionPad'),next=add('button',row,'sectionNext'),
    help=add('span',row,'sectionHelp');
  const style=document.createElement('style');style.textContent=`
    [data-section-row]:not([hidden]){display:grid;grid-template-columns:auto minmax(0,auto) auto minmax(0,1fr);align-items:center;gap:4px;min-width:0}
    [data-section-row] button,[data-section-pad]{color:var(--text);background:var(--bg);border:1px solid var(--line);border-radius:5px;height:25px;font:inherit;font-size:11px;padding:1px 5px}
    [data-section-row] :focus-visible{outline:2px solid var(--accent);outline-offset:-2px}
    [data-section-pad]{display:grid;place-items:center;cursor:default}
    [data-section-short]{display:none}@media(max-width:540px){[data-section-long]{display:none}[data-section-short]{display:inline}}
    body:has([data-section-row]:not([hidden])) #notice{bottom:auto;top:2px}
    [data-section-help]{font-size:11px;line-height:1.1}
    @media(max-width:500px){.split-actions[data-sections=on] button{padding-inline:2px}.split-actions[data-sections=on] #split-axis{max-width:17vw}}
  `;document.head.appendChild(style);
  for(const el of [toggle,prev,next])el.type='button';row.hidden=toggle.hidden=true;
  row.setAttribute('role','group');row.id='section-rail';help.id='section-rail-help';
  toggle.setAttribute('aria-controls',row.id);pad.setAttribute('aria-describedby',help.id);
  const short=add('span',toggle,'sectionShort'),long=add('span',toggle,'sectionLong');short.textContent='§⇅';
  pad.tabIndex=0;pad.setAttribute('role','group');pad.setAttribute('aria-keyshortcuts','ArrowUp ArrowDown');
  prev.textContent='↑';next.textContent='↓';
  const copy={
    en:['Read sections together','Wheel here only. Pages scroll separately.','Previous section','Next section','Open or close section controls'],
    ru:['По разделам вместе','Колесо только здесь. Страницы отдельно.','Предыдущий раздел','Следующий раздел','Открыть или закрыть управление разделами']
  };
  let revision=null,armed=false,available=false,until=0,lastWheel=-Infinity;
  const ready=e=>e.isTrusted&&available&&!section.hidden&&!document.hidden;
  const issue=(kind,fields)=>send({action:'heading_sync',operation:{kind,revision,...fields}});
  const unmodified=e=>!e.ctrlKey&&!e.metaKey&&!e.altKey&&!e.shiftKey;
  const step=(e,direction)=>{
    if(!ready(e)||!armed||!unmodified(e)||row.hidden)return;
    e.preventDefault();
    if(performance.now()<until)return;
    until=performance.now()+300;issue('step',{direction});
  };
  const click=(el,action)=>{let at=null;
    el.addEventListener('pointerdown',e=>{at=e.isTrusted?revision:null});
    el.addEventListener('pointercancel',()=>{at=null});
    el.addEventListener('keydown',e=>{if(e.key===' '||e.key==='Enter'){if(e.repeat){e.preventDefault();return}at=revision}});
    el.addEventListener('click',e=>{const started=at;at=null;if(ready(e)&&!el.hidden&&!el.closest('[hidden]')&&(started===null||started===revision)&&unmodified(e))action(e)});
  };
  click(toggle,()=>issue('rail',{enabled:!armed}));
  click(prev,e=>step(e,'previous'));click(next,e=>step(e,'next'));
  // Clicking the pad just focuses it; explicit arrow buttons support touch.
  pad.addEventListener('wheel',e=>{
    if(!ready(e)||!armed||!unmodified(e)||document.activeElement!==pad||!e.cancelable||!Number.isFinite(e.deltaY)||!Number.isFinite(e.deltaX)||
       ![0,1,2].includes(e.deltaMode)||Math.abs(e.deltaX)>=Math.abs(e.deltaY)||
       Math.abs(e.deltaY)<(e.deltaMode===0?32:1))return;
    // One section per burst; never queue momentum for later replay.
    const now=performance.now(),gap=now-lastWheel;lastWheel=now;
    if(gap<300){e.preventDefault();return}
    step(e,e.deltaY>0?'next':'previous');
  },{passive:false});
  pad.addEventListener('keydown',e=>{
    if(!e.repeat&&document.activeElement===pad&&['ArrowUp','ArrowDown'].includes(e.key))step(e,e.key==='ArrowDown'?'next':'previous');
  });
  return {render(s){
    const valid=s&&typeof s.revision==='string'&&/^(0|[1-9][0-9]{0,19})$/.test(s.revision);
    if(valid&&revision!==null&&BigInt(s.revision)<BigInt(revision))return;
    const was=armed;if(valid)revision=s.revision;available=!!valid&&s.status==='on';armed=available&&s.rail===true;
    const [title,tip,back,forward,disclosure]=document.documentElement.lang==='en'?copy.en:copy.ru;
    const restoring=row.contains(document.activeElement);
    toggle.hidden=!available;row.hidden=!armed;addresses.hidden=armed;
    actions.dataset.sections=available?'on':'off';toggle.title=title+'. '+disclosure;
    toggle.setAttribute('aria-label',title);toggle.setAttribute('aria-expanded',String(armed));
    row.setAttribute('aria-label',title);long.textContent=pad.textContent=title;pad.title=tip;pad.setAttribute('aria-label',title);
    for(const [el,text] of [[prev,back],[next,forward]]){el.title=text;el.setAttribute('aria-label',text)}
    help.textContent=tip;
    if(armed&&!was&&document.activeElement===toggle)pad.focus();
    if(!armed&&restoring){const fallback=available?toggle:actions.querySelector('[data-sync-toggle]:not([hidden])');fallback?.focus()}
  }};
})
