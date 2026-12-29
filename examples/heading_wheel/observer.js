// One-shot fixture object in an isolated execution context. No page IPC,
// binding on window, DOM changes, focus changes, input generation or logging.
(() => {
  'use strict';
  const doc=document, href=location.href;
  let trusted=0,rejected=0,direction=0,last=null;
  function wheel(e){
    if(!e.isTrusted||doc!==document||location.href!==href||
       document.visibilityState!=='visible'||e.defaultPrevented||
       e.altKey||e.ctrlKey||e.metaKey||e.shiftKey||!Number.isFinite(e.deltaY)||
       !Number.isFinite(e.deltaX)||Math.abs(e.deltaX)>=Math.abs(e.deltaY)||
       ![0,1,2].includes(e.deltaMode)||e.target?.closest?.('input,textarea,select,button,[contenteditable],iframe')){
      rejected=Math.min(65535,rejected+1);return;
    }
    trusted=Math.min(65535,trusted+1);direction=Math.sign(e.deltaY);last=performance.now();
  }
  window.addEventListener('wheel',wheel,{passive:true});
  return Object.freeze({
    sample(){
      if(doc!==document||location.href!==href||window.top!==window||window.length!==0||!doc.scrollingElement)return null;
      const y=Math.round(doc.scrollingElement.scrollTop);
      return {trusted,rejected,direction,y,age_ms:last===null?null:Math.max(0,Math.round(performance.now()-last))};
    },
    dispose(){window.removeEventListener('wheel',wheel);return true}
  });
})()
