/*
 * Explicit, one-shot page evidence. This is a function expression, not an
 * initialization script. It does not register a listener, use IPC/network,
 * inspect control values, persist a DOM reference or install markup.
 * The native host owns the request/document identity and permission to read.
 *
 * Representation: literal, layout-visible, non-editable LIGHT DOM text-node
 * slices in document order. Newline separates distinct block containers or
 * excluded regions. Frames, forms, hidden branches and generated content
 * are deliberately outside the representation. Unknown layout is incomplete.
 * Reading in the main world is not a security boundary against page JS.
 */
(request => {
  'use strict';
  const MAX_PAGE = 32 * 1024, MAX_SELECTION = 8 * 1024, MAX_NODES = 6000,
    MAX_DEPTH = 96, MAX_RECTS = 4096, MAX_URL = 8192;
  const actions = ['selection', 'snapshot', 'locate','revisit'];
  const result = status => ({ status });
  const excludedTags = new Set(['script','style','noscript','template','iframe','frame','portal',
    'fencedframe','embed','object','canvas','svg','math','audio','video','form','input',
    'textarea','select','option','button','datalist','output','meter','progress']);
  const editableRoles = new Set(['textbox','searchbox','combobox','spinbutton','slider','listbox']);
  const budget = new TextEncoder();
  try {
    if (!request || !actions.includes(request.action) || window.top !== window ||
        document.readyState !== 'complete' || !document.body ||
        document.designMode.toLowerCase() !== 'off' ||
        !['http:','https:'].includes(location.protocol)) return result('ineligible');
    if (typeof request.url !== 'string' || request.url.length > MAX_URL ||
        location.href !== request.url) return result('stale');
    // Top-layer rendering may make ordinary document layout misleading.
    if (request.action!=='revisit' && document.querySelector(':modal,:popover-open')) return result('incomplete');
    const selectionMode = request.action === 'selection';
    const limit = selectionMode ? MAX_SELECTION : MAX_PAGE;
    let selected = null;
    if (selectionMode) {
      const focus = document.activeElement;
      if (focus && (focus.isContentEditable || focus.closest('form,input,textarea,select,[contenteditable],iframe,frame,embed,object')))
        return result('ineligible');
      const s = window.getSelection();
      if (!s || s.rangeCount !== 1 || s.isCollapsed) return result('ineligible');
      selected = s.getRangeAt(0).cloneRange();
      if (selected.startContainer.getRootNode() !== document ||
          selected.endContainer.getRootNode() !== document ||
          !document.body.contains(selected.startContainer) ||
          !document.body.contains(selected.endContainer)) return result('ineligible');
    }
    function bounded(t, max) {
      return typeof t === 'string' && t.length <= max &&
        (typeof t.isWellFormed !== 'function' || t.isWellFormed()) &&
        !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/u.test(t) &&
        budget.encode(t).length <= max;
    }
    const revisit=request.action==='revisit';
    if (revisit && (document.visibilityState!=='visible' || location.href.includes('?') ||
        location.href.includes('#') || !Array.isArray(request.literals) ||
        request.literals.length<1 || request.literals.length>4 ||
        !request.literals.every(q=>bounded(q,MAX_SELECTION)&&q.trim()))) return result('unknown');
    if(revisit){
      // A pointer-transparent positioned overlay or generated box can cover
      // normal-flow glyphs without being reported by elementFromPoint. Decline
      // complex paint before looking at any text. Never inspect control values,
      // textContent, generated strings, or descendant frame documents.
      const walk=document.createTreeWalker(document.documentElement,NodeFilter.SHOW_ELEMENT);
      const start=performance.now(),neg=s=>['marginTop','marginBottom','marginLeft','marginRight'].some(k=>parseFloat(s[k])<0);
      const layers=s=>s.position!=='static'||s.transform!=='none'||s.cssFloat!=='none'||neg(s);
      let el=document.documentElement,n=0;
      do{
        if(++n>512 || performance.now()-start>50)return result('unknown');
        const css=getComputedStyle(el);
        if(css.display==='none'||css.visibility!=='visible')continue;
        if(el.matches(':modal,:popover-open') || layers(css) ||
           css.mixBlendMode!=='normal' || css.pointerEvents==='none' || css.textShadow!=='none' ||
           el.shadowRoot || el.localName.includes('-') ||
           ['::before','::after'].some(p=>layers(getComputedStyle(el,p))))
          return result('unknown');
      }while((el=walk.nextNode()));
    }
    if (request.action === 'locate' && (!bounded(request.expected,MAX_PAGE) ||
        !bounded(request.literal,MAX_SELECTION) || !request.literal.trim() ||
        !Number.isSafeInteger(request.start) || !Number.isSafeInteger(request.end) ||
        request.start < 0 || request.start >= request.end || request.end > request.expected.length))
      return result('ineligible');

    let partialRevisit=false;
    let text='', bytes=0, examined=0, rects=0, lastBlock=null, gap=false, lineBreak=false;
    const spans=[], barriers=[];
    const append = value => {
      if (value.length > limit - text.length) return false;
      if (!bounded(value, limit)) return false;
      bytes += budget.encode(value).length;
      if (bytes > limit) return false;
      text += value;
      return true;
    };
    const transparent = c => c === 'transparent' ||
      /^rgba\([^)]*,\s*0(?:\.0+)?\s*\)$/i.test(c) ||
      /\/\s*0(?:\.0+)?%?\s*\)$/i.test(c);
    const rect = el => {
      const b = el.getBoundingClientRect();
      // Scrollbar chrome isn't evidence. clientWidth/Height excludes it.
      return {left:b.left+el.clientLeft,top:b.top+el.clientTop,
        right:b.left+el.clientLeft+el.clientWidth,bottom:b.top+el.clientTop+el.clientHeight};
    };
    function elementState(el,parent) {
      const tag=el.localName;
      if (el.namespaceURI !== 'http://www.w3.org/1999/xhtml' || excludedTags.has(tag) ||
          el.hidden || el.inert || el.getAttribute('aria-hidden')?.trim().toLowerCase()==='true' ||
          el.hasAttribute('contenteditable') || el.isContentEditable ||
          (el.getAttribute('role')||'').toLowerCase().split(/\s+/).some(r=>editableRoles.has(r)) ||
          (tag==='dialog' && !el.open)) return {kind:'skip'};
      // The closed portion of <details> isn't part of the rendered surface.
      if (el.parentElement?.localName==='details' && !el.parentElement.open && tag!=='summary')
        return {kind:'skip'};
      const s=getComputedStyle(el);
      if (s.display==='none' || s.visibility!=='visible' || Number(s.opacity)===0 ||
          s.contentVisibility==='hidden') return {kind:'skip'};
      // Conservatively decline unsupported visual mappings instead of using
      // an apparently complete prefix. No shadow tree traversal, including
      // custom-element hosts whose shadow tree can be closed.
      if (el.shadowRoot || tag.includes('-') || s.contentVisibility==='auto' ||
          s.clip!=='auto' || s.clipPath!=='none' || s.transform!=='none' ||
          (s.rotate && s.rotate!=='none') || (s.scale && s.scale!=='none') ||
          (s.translate && s.translate!=='none') || (s.perspective && s.perspective!=='none') ||
          s.filter!=='none' || (s.maskImage && s.maskImage!=='none') ||
          (s.webkitLineClamp && s.webkitLineClamp!=='none') ||
          (s.lineClamp && !['none',''].includes(s.lineClamp))) return {kind:'unknown'};
      // Off-screen text is eligible when it is in the ordinary scrollable
      // document; fixed descendants instead belong to the current viewport.
      const root=el===document.body || el===document.documentElement;
      const viewportClip=(s.position==='fixed') || (root &&
        ['hidden','clip'].includes(s.overflowY));
      const clipX=!root && !['visible',''].includes(s.overflowX);
      const clipY=!root && !['visible',''].includes(s.overflowY);
      let clips=parent?.clips || [], block=parent?.block || null;
      if (clipX || clipY) clips=[...clips,{...rect(el),clipX,clipY}];
      if (viewportClip) clips=[...clips,{left:0,top:0,right:innerWidth,bottom:innerHeight,clipX:true,clipY:true}];
      if (!s.display.startsWith('inline') && s.display!=='contents' && s.display!=='ruby')
        block=el;
      return {kind:'ok',style:s,clips,block};
    }
    // No node's text data is used until structure, ancestry, style and the
    // actual rendered Range have all been inspected.
    function textRange(node,state) {
      if (!state || state.kind!=='ok') return {kind:'skip'};
      if (node.parentElement?.localName==='details' && !node.parentElement.open)
        return {kind:'skip'};
      const s=state.style;
      if (transparent(s.color) || transparent(s.webkitTextFillColor) ||
          Number.parseFloat(s.fontSize)===0 || (s.webkitTextSecurity && s.webkitTextSecurity!=='none'))
        return {kind:'skip'};
      if (s.textTransform!=='none') return {kind:'unknown'};
      let from=0,to=node.length;
      if (selected) {
        if (node===selected.startContainer) from=selected.startOffset;
        if (node===selected.endContainer) to=selected.endOffset;
      }
      if (from===to) return {kind:'empty'};
      if (to-from>limit) return {kind:'limit'};
      const range=document.createRange();
      range.setStart(node,from);range.setEnd(node,to);
      const boxes=range.getClientRects();
      if ((rects+=boxes.length)>MAX_RECTS) return {kind:'limit'};
      // A zero-area range has no visible glyph/spacing representation.
      const docWidth=Math.max(document.documentElement.scrollWidth,innerWidth),
        docHeight=Math.max(document.documentElement.scrollHeight,innerHeight);
      let visible=0, clipped=0;
      for (const b of boxes) {
        if (!b.width || !b.height) continue;
        if(revisit){
          // Passive reads are stricter than an explicit snapshot: never fetch
          // text from an off-viewport or covered range. Such omissions cannot
          // establish absence, and joining across them cannot establish a match.
          const y=(b.top+b.bottom)/2;
          if(b.left<0 || b.top<0 || b.right>innerWidth || b.bottom>innerHeight ||
              ![b.left+b.width*0.1,(b.left+b.right)/2,b.right-b.width*0.1].every(
                x=>document.elementFromPoint(x,y)===node.parentElement))return {kind:'partial'};
        }
        let hidden=(b.right+scrollX<=0 || b.bottom+scrollY<=0 ||
          b.left+scrollX>=docWidth || b.top+scrollY>=docHeight);
        let partial=(b.left+scrollX < -1 || b.top+scrollY < -1 ||
          b.right+scrollX > docWidth+1 || b.bottom+scrollY > docHeight+1);
        for (const c of state.clips) {
          if ((c.clipX && (b.right<=c.left || b.left>=c.right)) ||
              (c.clipY && (b.bottom<=c.top || b.top>=c.bottom))) hidden=true;
          if ((c.clipX && (b.left<c.left-1 || b.right>c.right+1)) ||
              (c.clipY && (b.top<c.top-1 || b.bottom>c.bottom+1))) partial=true;
        }
        if (hidden || partial) clipped++;
        if (!hidden) visible++;
      }
      if (!visible) return {kind:'skip'};
      if (clipped) return {kind:'unknown'};
      return {kind:'ok',from,to};
    }
    const intersects=node=>!selected || selected.intersectsNode(node);
    // Inspect root inheritance too. Do not visit <head> or its data.
    const root=elementState(document.documentElement,null);
    if (root.kind!=='ok') return result(root.kind==='unknown'?'incomplete':'ineligible');
    // Bounded iterative traversal: no querySelectorAll or copying child lists.
    const stack=[{node:document.body,parent:root,depth:0}];
    while (stack.length) {
      const {node,parent,depth}=stack.pop();
      if (++examined>MAX_NODES || depth>MAX_DEPTH) return result('limit');
      if (node!==document.body && node.nextSibling) stack.push({node:node.nextSibling,parent,depth});
      if (!intersects(node)) continue;
      if (node.nodeType===Node.ELEMENT_NODE) {
        const state=elementState(node,parent);
        if (state.kind==='unknown') return result('incomplete');
        if (state.kind==='skip') {
          if (selected) return result('ineligible');
          gap=true;continue;
        }
        if (node.localName==='br') {lineBreak=true;continue;}
        if (node.firstChild) stack.push({node:node.firstChild,parent:state,depth:depth+1});
        continue;
      }
      if (node.nodeType!==Node.TEXT_NODE) continue;
      const f=textRange(node,parent);
      if (f.kind==='empty') continue;
      if (f.kind==='partial'){gap=true;partialRevisit=true;continue}
      if (f.kind==='unknown') return result('incomplete');
      if (f.kind==='limit') return result('limit');
      if (f.kind==='skip') {
        if (selected) return result('ineligible');
        // Unrendered whitespace/closed descendants cannot fabricate a quote
        // across an explicitly excluded region.
        gap=true;continue;
      }
      const value=node.substringData(f.from,f.to-f.from);
      if (text && (gap || lineBreak || lastBlock!==parent.block)) {
        if (gap) barriers.push(text.length);
        if (!append('\n')) return result('limit');
      }
      const start=text.length;
      if (!append(value)) return result('limit');
      spans.push({node,from:f.from,start,end:text.length});
      lastBlock=parent.block;gap=false;lineBreak=false;
    }
    if (location.href!==request.url) return result('stale');
    if (selectionMode && !text.trim()) return result('ineligible');
    if (revisit) {
      // No page text, offsets or replacement values leave this isolated call.
      // Never infer a match across a form or another excluded branch.
      const marks=request.literals.map(q=>{
        const pos=text.indexOf(q);
        return pos<0?(partialRevisit?null:false):barriers.some(b=>pos<=b && b<pos+q.length)?null:true;
      });
      return {status:'checked',marks};
    }
    if (request.action!=='locate') return {status:'ok',url:request.url,text};

    // Recompute the complete eligible representation for EVERY location
    // action. Equal URL, navigation serial, or old offsets aren't sufficient.
    if (text!==request.expected) return result('stale');
    const match=text.indexOf(request.literal);
    if (match<0) return result('missing');
    if (text.indexOf(request.literal,match+1)>=0) return result('ambiguous');
    if (match!==request.start || match+request.literal.length!==request.end)
      return result('stale');
    if (barriers.some(b=>request.start<=b && request.end>b)) return result('incomplete');
    const a=spans.find(s=>s.start<=request.start && request.start<s.end);
    const b=spans.find(s=>s.start<request.end && request.end<=s.end);
    if (!a || !b || !a.node.isConnected || !b.node.isConnected) return result('incomplete');
    // Offsets index literal text-node slices, not HTML or a string searched in
    // innerHTML. A synchronous operation leaves no asynchronous DOM-use race.
    const target=document.createRange();
    target.setStart(a.node,a.from+request.start-a.start);
    target.setEnd(b.node,b.from+request.end-b.start);
    const boxes=target.getClientRects();
    if (!boxes.length || location.href!==request.url) return result('stale');
    const box=boxes[0];
    if (![box.top,box.bottom,box.left,box.right].every(Number.isFinite)) return result('incomplete');
    // An anchor inside the viewport can still be entirely under a pinned
    // header. Only treat ordinary opaque fixed/sticky boxes as known covers:
    // a transparent or complex hit-test result does not prove occlusion.
    const anchor=a.node.parentElement;
    const unrelated=el=>el && anchor && !anchor.contains(el) && !el.contains(anchor);
    const plainPaint=s=>s.opacity==='1' && s.mixBlendMode==='normal' &&
      s.filter==='none' && s.clipPath==='none' && (!s.maskImage || s.maskImage==='none');
    function opaquePinnedAt(x,y) {
      let el=document.elementFromPoint(x,y),depth=0;
      while (unrelated(el) && depth++<MAX_DEPTH) {
        const css=getComputedStyle(el);
        if (['fixed','sticky'].includes(css.position) &&
            /^rgb\(\d+,\s*\d+,\s*\d+\)$/.test(css.backgroundColor) &&
            css.backgroundImage==='none' && css.backgroundClip==='border-box' &&
            ['borderTopLeftRadius','borderTopRightRadius','borderBottomLeftRadius','borderBottomRightRadius']
              .every(k=>css[k]==='0px')) {
          const r=el.getBoundingClientRect();
          if (x>r.left && x<r.right && y>r.top && y<r.bottom) {
            // A solid descendant of a translucent/complex ancestor is not
            // necessarily an opaque cover. Keep those cases unclassified.
            let layer=el,d=0;
            while (layer && d++<MAX_DEPTH && plainPaint(getComputedStyle(layer)))
              layer=layer.parentElement;
            if (!layer) return true;
          }
        }
        el=el.parentElement;
      }
      return false;
    }
    function covered(b) {
      const left=Math.max(0,b.left),right=Math.min(innerWidth,b.right),
        top=Math.max(0,b.top),bottom=Math.min(innerHeight,b.bottom);
      return right>left && bottom>top && [0.1,0.5,0.9].every(f=>
        opaquePinnedAt(left+(right-left)*f,(top+bottom)/2));
    }
    const pinnedCover=covered(box);
    const dy=(pinnedCover || box.top<0 || box.bottom>innerHeight)?box.top-innerHeight/2:0;
    const dx=(pinnedCover || box.left<0 || box.right>innerWidth)?box.left-innerWidth/2:0;
    if (dx || dy) window.scrollBy({top:dy,left:dx,behavior:'instant'});
    // A scroll attempt is not automatically a successful reveal. Verify the
    // anchor still exists and intersects the actual viewport.
    const landed=target.getClientRects()[0];
    if (location.href!==request.url || !a.node.isConnected || !b.node.isConnected)
      return result('stale');
    if (!landed || landed.right<=0 || landed.bottom<=0 ||
        landed.left>=innerWidth || landed.top>=innerHeight || covered(landed)) return result('incomplete');
    return result('ok');
  } catch (_) {
    // Do not reflect website data/exceptions back to the toolbar.
    return result('incomplete');
  }
})
