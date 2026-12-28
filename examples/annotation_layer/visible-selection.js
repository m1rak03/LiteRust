// Isolated-world preflight for a user reselecting a quote. Only a simple,
// already visible single-text-node selection is supported; no scrolling/markup.
// Compose with the same C7 selection validator rather than adding a second scraper.
((url, readEvidence) => {
  try {
    if (window !== top || document.visibilityState !== 'visible' || location.href !== url)
      return {status:'stale'};
    const selection = getSelection();
    if (!selection || selection.rangeCount !== 1 || selection.isCollapsed) return {status:'ineligible'};
    const range = selection.getRangeAt(0), node = range.startContainer;
    if (!node.isConnected || node.nodeType !== Node.TEXT_NODE || node !== range.endContainer ||
        node.getRootNode() !== document || !node.parentElement) return {status:'ineligible'};
    const rects=range.getClientRects(), width=document.documentElement.clientWidth, height=document.documentElement.clientHeight;
    if (!rects.length || rects.length>16) return {status:'incomplete'};
    for (const r of rects) {
      if (![r.left,r.top,r.right,r.bottom].every(Number.isFinite) ||
          r.width<1 || r.height<1 || r.left<0 || r.top<0 || r.right>width || r.bottom>height)
        return {status:'incomplete'};
      // Reject a covered sample point. This is not a general pixel/contrast oracle.
      for (const x of [.1,.5,.9]) if (document.elementFromPoint(r.left+r.width*x,r.top+r.height*.5)!==node.parentElement)
        return {status:'incomplete'};
    }
    // Hit-testing ignores paint-only layers. For this narrow spike reject *any*
    // intersecting foreign box, even one painted behind the selected text. Only
    // geometry/style are inspected during this bounded, explicit check: no
    // other elements' text, attributes containing user data or control values.
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT);
    const ancestors = new Set();
    for(let e=node.parentElement;e;e=e.parentElement) {
      if(ancestors.size>=96) return {status:'incomplete'};
      ancestors.add(e);
    }
    let count=0;
    for(let e=document.documentElement;e;e=e===document.documentElement?document.body:walker.nextNode()) {
      if (++count>600) return {status:'incomplete'};
      // Unknown paint can extend beyond the principal element's box.
      if (e.shadowRoot || e.localName.includes('-') ||
          ['::before','::after'].some(p=>!['none','normal'].includes(getComputedStyle(e,p).content)))
        return {status:'incomplete'};
      const paint=getComputedStyle(e);
      if (paint.boxShadow!=='none' || paint.textShadow!=='none' || paint.filter!=='none' ||
          paint.outlineStyle!=='none' && parseFloat(paint.outlineWidth)>0) return {status:'incomplete'};
      if (ancestors.has(e)) continue;
      const b=e.getBoundingClientRect();
      if (b.width>0 && b.height>0 && Array.from(rects).some(r=>
          b.left<r.right && b.right>r.left && b.top<r.bottom && b.bottom>r.top))
        return {status:'incomplete'};
    }
    return readEvidence({action:'selection',url});
  } catch (_) { return {status:'incomplete'} }
})
