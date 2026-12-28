// Local presentation only: no navigation, IPC, persistence or remote assets.
// The host owns authorization and passes onVisit(url, decimalStringId).
(() => {
  'use strict';
  const LIMIT = 1500, U64 = '18446744073709551615', STEP = 28, ROW = 67, PAD = 14;
  const mounted = new WeakMap();
  let nextInstance = 0;
  const text = {
    ru:{name:'Дерево посещений',search:'Поиск по дереву',hint:'Название или адрес',out:'Уменьшить',reset:'Сбросить масштаб',in:'Увеличить',
      help:'Стрелки выбирают страницы и раскрывают ветви. Enter открывает страницу. Потяните дерево для прокрутки.',
      empty:'Нет посещений для дерева.',none:'Ничего не найдено.',matches:'Совпадения',pages:'Посещения',first:'Предыдущее совпадение',next:'Следующее совпадение',
      open:'Открыть',expand:'Развернуть ветвь',collapse:'Свернуть ветвь'},
    en:{name:'History tree',search:'Search the tree',hint:'Title or address',out:'Zoom out',reset:'Reset zoom',in:'Zoom in',
      help:'Use the arrow keys to select pages and expand branches. Enter opens a page. Drag the tree to pan.',
      empty:'No visits in the tree.',none:'No matches.',matches:'Matches',pages:'Visits',first:'Previous match',next:'Next match',
      open:'Open',expand:'Expand branch',collapse:'Collapse branch'}
  };
  function idOf(v) {
    if (typeof v === 'number' && Number.isSafeInteger(v) && v >= 0) return String(v);
    if (typeof v !== 'string' || v.length > 20 || !/^(?:0|[1-9][0-9]*)$/.test(v)) return null;
    return v.length < 20 || v <= U64 ? v : null;
  }
  function webUrl(v) {
    if (typeof v !== 'string' || v.length > 8192 || v.trim() !== v || /[\u0000-\u001f\u007f-\u009f]/u.test(v)) return false;
    try {
      const u = new URL(v);
      return /^https?:$/.test(u.protocol) && !!u.hostname && !u.username && !u.password && u.href.length <= 8192;
    } catch { return false; }
  }
  function forest(data) {
    const nodes = new Map(), seen = new Set();
    for (const v of Array.isArray(data) ? data.slice(-LIMIT) : []) {
      if (!v || typeof v !== 'object') continue;
      const id = idOf(v.id);
      if (id === null) continue;
      if (seen.has(id)) { nodes.delete(id); continue; } // Never choose between two visits with one ID.
      seen.add(id);
      if (!webUrl(v.url)) continue;
      const title = typeof v.title === 'string' ? v.title.slice(0,2048) || v.url : v.url;
      nodes.set(id,{id, parent:idOf(v.parent_id), title, url:v.url, stamp:v.visited_at, children:[],
        find:(title+'\n'+v.url).toLowerCase()});
    }
    // All edges internal to a malformed cycle are unreliable. Preserve visits as
    // separate roots instead of silently inventing a direction or dropping them.
    const done = new Set();
    for (const n of nodes.values()) if (!done.has(n)) {
      const path = [], at = new Map();
      let cur = n;
      while (cur && !done.has(cur) && !at.has(cur)) {
        at.set(cur,path.length); path.push(cur); cur=nodes.get(cur.parent);
      }
      if (cur && at.has(cur)) for (let i=at.get(cur);i<path.length;i++) path[i].parent=null;
      for (const p of path) done.add(p);
    }
    const roots=[];
    for (const n of nodes.values()) {
      if (!nodes.has(n.parent)) n.parent=null;
      (nodes.get(n.parent)?.children || roots).push(n);
    }
    return {nodes,roots};
  }
  const el = (tag,cls,value) => {
    const e=document.createElement(tag);
    if(cls) e.className=cls;
    if(value !== undefined) e.textContent=value;
    return e;
  };
  const svgEl = tag => document.createElementNS('http://www.w3.org/2000/svg',tag);
  const button = (label,value) => {
    const b=el('button','ht-button',value); b.type='button';b.title=label;b.setAttribute('aria-label',label);return b;
  };
  function renderHistoryTree(root,data,options={}) {
    mounted.get(root)?.();
    const lang=options.language==='en'?'en':'ru', t=text[lang];
    const onVisit=typeof options.onVisit==='function'?options.onVisit:null;
    const {nodes,roots}=forest(data), prefix='ht-'+(++nextInstance)+'-';
    // Navigation uses actual depth-first visual order, not allocation order.
    // Build once, iteratively: even a 1,500-level branch cannot overflow the stack.
    const ordered=[], pending=roots.slice().reverse();
    while(pending.length){
      const n=pending.pop();ordered.push(n);
      for(let i=n.children.length-1;i>=0;i--)pending.push(n.children[i]);
    }
    const view=el('div','ht-view'),bar=el('div','ht-bar'),search=el('input','ht-search');
    search.type='search';search.placeholder=t.hint;search.autocomplete='off';search.maxLength=256;
    search.setAttribute('aria-label',t.search);
    const zoom=el('div','ht-controls'), less=button(t.out,'−'), reset=button(t.reset,'100%'), more=button(t.in,'+');
    zoom.append(less,reset,more);bar.append(search,zoom);
    const meta=el('div','ht-meta'),status=el('span','ht-status'),nav=el('div','ht-controls');
    status.setAttribute('role','status');nav.hidden=true;
    const prev=button(t.first,'‹'),next=button(t.next,'›');
    nav.append(prev,next);meta.append(status,nav);
    const help=el('div','ht-help',t.help);help.id=prefix+'help';
    const tree=el('div','ht-tree'),stage=el('div','ht-stage');
    tree.setAttribute('role','tree');tree.setAttribute('aria-label',t.name);
    tree.setAttribute('aria-describedby',help.id);tree.tabIndex=0;
    stage.setAttribute('role','presentation');tree.append(stage);view.append(bar,meta,tree,help);
    root.replaceChildren(view);

    const collapsed=new Set(), searchCollapsed=new Set(), scaleSteps=[.6,.8,1,1.25,1.5,2];
    const date=new Intl.DateTimeFormat(lang,{year:'numeric',month:'short',day:'numeric',hour:'2-digit',minute:'2-digit'});
    let query='', filter=null, matches=[], matchIds=new Set(), hit=0, rows=[], index=new Map(), active=null;
    let scaleIndex=2, depthMax=0, trunks=[], frame=0, observer, destroyed=false, windowKey='';
    let drag=null, suppressClick=false;
    const scale=()=>scaleSteps[scaleIndex], folds=()=>query?searchCollapsed:collapsed;
    const coord=depth=>PAD+STEP*depth, rowY=i=>PAD+ROW*i;
    const cardWidth=()=>Math.max(156,Math.min(350,tree.clientWidth/scale()-3*PAD));
    const inFilter=n=>!filter || filter.has(n.id);
    function syncActive() {
      const card=stage.querySelector('[data-node-id="'+(active??'')+'"]');
      if(card) tree.setAttribute('aria-activedescendant',card.id);
      else tree.removeAttribute('aria-activedescendant');
    }
    function draw(force=false) {
      if(destroyed) return;
      const s=scale(), width=cardWidth();
      const first=Math.max(0, Math.min(rows.length,Math.floor((tree.scrollTop/s-PAD)/ROW)-3));
      const end=Math.min(rows.length,Math.ceil(((tree.scrollTop+tree.clientHeight)/s-PAD)/ROW)+3);
      const key=[first,end,width,active,scaleIndex,hit].join(':');
      if(!force && key===windowKey) return;
      windowKey=key;
      stage.style.zoom=String(s);
      const stageW=coord(depthMax)+width+PAD;
      stage.style.width=stageW+'px';stage.style.height=(2*PAD+rows.length*ROW)+'px';
      const fragment=document.createDocumentFragment();
      // The SVG covers only the rendered band, not a 1,500-row image. Parent
      // trunks can cross the band even when both endpoints are off screen.
      const bandTop=first*ROW, bandHeight=(end-first)*ROW+2*PAD;
      const svg=svgEl('svg');svg.classList.add('ht-edges');svg.setAttribute('aria-hidden','true');
      svg.style.top=bandTop+'px';svg.setAttribute('width',String(stageW));svg.setAttribute('height',String(bandHeight));
      function path(d,parent,child) {
        const line=svgEl('path');line.setAttribute('d',d);
        if(child!==undefined){line.dataset.childId=child;line.dataset.parentId=parent;}
        svg.append(line);
      }
      for(const [parent,last] of trunks) {
        const y1=rowY(parent)+ROW-10-bandTop, y2=rowY(last)+26-bandTop;
        if(y2>=0 && y1<=bandHeight) path('M'+(coord(rows[parent].depth)+14)+' '+Math.max(0,y1)+'V'+Math.min(bandHeight,y2));
      }
      fragment.append(svg);
      for(let i=first;i<end;i++) {
        const {n,depth,pos,setSize,children}=rows[i], left=coord(depth),top=rowY(i);
        if(depth) path('M'+(left-14)+' '+(top+26-bandTop)+'H'+left,n.parent,n.id);
        const card=el('div','ht-card');card.setAttribute('role','treeitem');card.id=prefix+n.id;
        card.dataset.nodeId=n.id;card.style.left=left+'px';card.style.top=top+'px';card.style.width=width+'px';
        card.setAttribute('aria-level',String(depth+1));card.setAttribute('aria-posinset',String(pos));
        card.setAttribute('aria-setsize',String(setSize));
        if(n.id===active)card.classList.add('ht-active');
        if(matchIds.has(n.id))card.classList.add('ht-match');
        if(matches[hit]?.id===n.id)card.classList.add('ht-current-match');
        const toggle=el('span','ht-toggle');
        toggle.setAttribute('aria-hidden','true');
        if(children) {
          const closed=folds().has(n.id);
          card.setAttribute('aria-expanded',String(!closed));toggle.textContent=closed?'▸':'▾';
          toggle.title=closed?t.expand:t.collapse;
        } else {toggle.classList.add('ht-leaf');toggle.textContent='•';}
        const copy=el('span','ht-copy'),title=el('bdi','ht-title',n.title),url=el('bdi','ht-url',n.url);
        copy.append(title,url); card.append(toggle,copy);
        if(Number.isSafeInteger(n.stamp) && n.stamp>=0 && n.stamp<=8640000000000) {
          const when=date.format(n.stamp*1000);card.title=n.title+'\n'+n.url+'\n'+when;
          card.setAttribute('aria-label',n.title+', '+n.url+', '+when);
        } else card.title=n.title+'\n'+n.url;
        fragment.append(card);
      }
      stage.replaceChildren(fragment);syncActive();
    }
    function schedule(){ if(!frame) frame=requestAnimationFrame(()=>{frame=0;draw();}); }
    function updateStatus() {
      status.textContent=query?(matches.length?t.matches+': '+(hit+1)+'/'+matches.length:t.none):(nodes.size?t.pages+': '+nodes.size:t.empty);
    }
    function rebuild() {
      rows=[];index=new Map();depthMax=0;trunks=[];
      const stack=[], lastChild=new Map();
      function pushGroup(siblings,depth) {
        const visible=siblings.filter(inFilter);
        for(let j=visible.length-1;j>=0;j--) stack.push({n:visible[j],depth,pos:j+1,setSize:visible.length});
      }
      pushGroup(roots,0);
      while(stack.length){
        const row=stack.pop(), {n,depth}=row, idx=rows.length;
        row.children=n.children.some(inFilter);index.set(n.id,idx);rows.push(row);
        if(n.parent!==null) lastChild.set(index.get(n.parent),idx);
        depthMax=Math.max(depthMax,depth);
        if(row.children && !folds().has(n.id)) pushGroup(n.children,depth+1);
      }
      trunks=Array.from(lastChild);
      if(!index.has(active)) active=rows[0]?.n.id??null;
      tree.hidden=rows.length===0;
      tree.tabIndex=rows.length?0:-1;
      updateStatus();
      nav.hidden=matches.length<=1;
      windowKey='';draw(true);
    }
    function reveal(id) {
      const i=index.get(id);if(i===undefined)return;
      active=id;
      if(matchIds.has(id)) {hit=matches.findIndex(n=>n.id===id);updateStatus();}
      const x=coord(rows[i].depth)*scale(),y=rowY(i)*scale();
      const width=cardWidth()*scale(), height=(ROW-10)*scale();
      if(x<tree.scrollLeft)tree.scrollLeft=Math.max(0,x-PAD);
      else if(x+width>tree.scrollLeft+tree.clientWidth)tree.scrollLeft=x+width-tree.clientWidth+PAD;
      if(y<tree.scrollTop)tree.scrollTop=Math.max(0,y-PAD);
      else if(y+height>tree.scrollTop+tree.clientHeight)tree.scrollTop=y+height-tree.clientHeight+PAD;
      draw(true);
    }
    function jump(i) {
      if(!matches.length)return;
      hit=(i+matches.length)%matches.length;
      const n=matches[hit];
      for(let p=nodes.get(n.parent);p;p=nodes.get(p.parent))searchCollapsed.delete(p.id);
      rebuild();reveal(n.id);
    }
    search.addEventListener('input',()=>{
      query=search.value.slice(0,256).trim().toLowerCase();searchCollapsed.clear();filter=query?new Set():null;
      matches=[];matchIds=new Set();hit=0;
      if(query) for(const n of ordered) if(n.find.includes(query)) {
        matches.push(n);matchIds.add(n.id);
        for(let p=n;p && !filter.has(p.id);p=nodes.get(p.parent))filter.add(p.id);
      }
      tree.scrollTo(0,0);rebuild();if(matches.length)reveal(matches[0].id);
    });
    prev.onclick=()=>jump(hit-1);next.onclick=()=>jump(hit+1);
    function setZoom(i) {
      const old=scale();scaleIndex=Math.min(scaleSteps.length-1,Math.max(0,i));
      reset.textContent=Math.round(scale()*100)+'%';less.disabled=scaleIndex===0;more.disabled=scaleIndex===scaleSteps.length-1;
      const x=tree.scrollLeft/old,y=tree.scrollTop/old;
      draw(true);tree.scrollTo(x*scale(),y*scale());draw(true);
    }
    less.onclick=()=>setZoom(scaleIndex-1);more.onclick=()=>setZoom(scaleIndex+1);reset.onclick=()=>setZoom(2);
    function fold(row,close) {
      if(!row.children)return;
      if(close)folds().add(row.n.id);else folds().delete(row.n.id);
      active=row.n.id;rebuild();reveal(active);
    }
    tree.addEventListener('keydown',e=>{
      if(!e.isTrusted || e.altKey || e.ctrlKey || e.metaKey || !rows.length)return;
      const i=index.get(active)??0, row=rows[i], n=row.n;
      switch(e.key) {
        case 'Home':reveal(rows[0].n.id);break;
        case 'End':reveal(rows.at(-1).n.id);break;
        case 'ArrowDown':reveal(rows[Math.min(i+1,rows.length-1)].n.id);break;
        case 'ArrowUp':reveal(rows[Math.max(0,i-1)].n.id);break;
        case 'ArrowRight':
          if(row.children){ if(folds().has(n.id)) fold(row,false); else reveal(rows[i+1].n.id); } break;
        case 'ArrowLeft':
          if(row.children&&!folds().has(n.id))fold(row,true);else if(n.parent!==null)reveal(n.parent);break;
        case 'Enter': {
          if(e.repeat)break;
          // Panning can leave the selected visit outside the viewport. Show it
          // first; never activate an invisible previous selection.
          const card=stage.querySelector('[data-node-id="'+n.id+'"]')?.getBoundingClientRect();
          const port=tree.getBoundingClientRect();
          if(!card || card.right<=port.left || card.left>=port.right || card.bottom<=port.top || card.top>=port.bottom)reveal(n.id);
          else onVisit?.(n.url,n.id);
          break;
        }
        default:return;
      }
      e.preventDefault();
    });
    tree.addEventListener('click',e=>{
      if(!e.isTrusted || suppressClick || e.button!==0 || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey)return;
      const card=e.target.closest?.('[role=treeitem]');if(!card || !stage.contains(card))return;
      const i=index.get(card.dataset.nodeId);if(i===undefined)return;
      const row=rows[i];active=row.n.id;tree.focus({preventScroll:true});
      if(row.children && e.target.closest('.ht-toggle')) fold(row,!folds().has(active));
      else {reveal(active);onVisit?.(row.n.url,active);}
    });
    // Native touch scrolling remains intact; mouse drag also works over cards.
    tree.addEventListener('pointerdown',e=>{
      if(e.button!==0)return;
      suppressClick=false;
      if(e.pointerType==='mouse')drag={id:e.pointerId,x:e.clientX,y:e.clientY,left:tree.scrollLeft,top:tree.scrollTop};
    });
    tree.addEventListener('pointermove',e=>{
      if(!drag || e.pointerId!==drag.id)return;
      if(!(e.buttons&1)){drag=null;return;}
      const dx=e.clientX-drag.x,dy=e.clientY-drag.y;
      if(!suppressClick && Math.max(Math.abs(dx),Math.abs(dy))<=5)return;
      if(!suppressClick){suppressClick=true;tree.setPointerCapture(e.pointerId);tree.classList.add('ht-panning');}
      tree.scrollTo(drag.left-dx,drag.top-dy);
    });
    const stop=()=>{drag=null;tree.classList.remove('ht-panning');};
    tree.addEventListener('pointerup',stop);tree.addEventListener('pointercancel',stop);tree.addEventListener('lostpointercapture',stop);
    tree.addEventListener('scroll',schedule,{passive:true});
    observer=new ResizeObserver(schedule);observer.observe(tree);
    function destroy(){
      if(destroyed)return;
      destroyed=true;observer.disconnect();cancelAnimationFrame(frame);mounted.delete(root);view.remove();
    }
    mounted.set(root,destroy);rebuild();return {destroy};
  }
  window.renderHistoryTree=renderHistoryTree;
})();
