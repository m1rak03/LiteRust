// Fixture only: no events, IPC or application mutations; consumed by Rust and Chromium preflight.
((sel,started,origin,guard,peekWidth=null) => {
  if(!guard||document.readyState!=='complete'||document.visibilityState!=='visible')return 'document';
  const el=document.querySelector(sel);
  if(!el||el.disabled||el.closest('[hidden],[inert]'))return 'unavailable';
  const key=Symbol.for('literust.owned-navigation-hit');
  if((started||peekWidth!==null)&&window[key]!==el)return 'replaced';
  // The owned native peek receipt and terminal bounds can arrive before the
  // renderer applies them. Never press in the stale collapsed viewport.
  if(peekWidth!==null&&(!el.matches(':hover')||!document.body.classList.contains('expanded')||
      innerWidth!==Math.round(peekWidth)))return 'peek';
  if(!started){
    el.scrollIntoView({block:'nearest',inline:'nearest'});
    // The real toolbar animates the parent of the button. Its hit point is
    // valid throughout that animation, but dispatch must not start there.
    for(let node=el;node;node=node.parentElement){
      if(node.getAnimations().some(a=>a.playState!=='finished'&&a.playState!=='idle'&&
        a.effect?.getKeyframes().some(k=>['transform','translate','scale','rotate','top','left','width','height'].some(p=>p in k))))return 'motion';
    }
    if(window[key]!==el){window[key]=el;return 'candidate';}
  }
  const r=el.getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2;
  if(!r.width||!r.height||x<0||y<0||x>=innerWidth||y>=innerHeight||!el.contains(document.elementFromPoint(x,y)))return 'occluded';
  if(started&&(!origin||!el.contains(document.elementFromPoint(...origin))))return 'origin-occluded';
  if(!started)requestAnimationFrame(()=>{}); // ensure a new frame even for a static/reduced-motion document
  const t=document.timeline.currentTime;
  if(t==null)return 'document';
  return [x,y,el===document.activeElement,t,innerWidth,innerHeight,el.closest('.hub-panel')?.id||''];
})
