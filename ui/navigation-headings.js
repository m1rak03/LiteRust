// Standalone expression. The native owner must retain this object per document,
// in an isolated execution world, only while explicit split sync is enabled.
// Do not publish it on window or install a page-message listener. No input,
// selection, URLs, HTML, clipboard, background listeners or persistence.
(() => {
  'use strict';
  const doc = document, href = location.href;
  const maxNodes = 4096, maxHeadings = 128, maxBytes = 192;
  const skip = 'input,textarea,select,button,form,option,optgroup,datalist,output,' +
    'script,style,template,noscript,iframe,frame,object,embed,svg,math,' +
    '[hidden],[inert],[aria-hidden="true" i],[contenteditable],[role="textbox" i]';
  const inline = /^(A|B|BDI|CODE|EM|I|KBD|MARK|S|SMALL|SPAN|STRONG|SUB|SUP|U)$/;
  const visible = node => node.checkVisibility({
    opacityProperty:true, visibilityProperty:true, contentVisibilityAuto:true
  });
  const encoder = new TextEncoder();
  let highest = 0n, last = null, applied = null;

  // A limited simple-text profile, not a universal accessibility/render tree.
  // Unsupported rich/CSS headings fail the whole capture, not just the row:
  // a row dropped on a partial scan could make a duplicate look unique.
  function label(heading) {
    let parts = [], length = 0, nodes = 0;
    function read(node) {
      if (++nodes > 64) return false;
      if (node.nodeType === Node.TEXT_NODE) {
        length += node.length;
        if (length > maxBytes) return false;
        parts.push(node.data);
        return true;
      }
      if (node.nodeType === Node.COMMENT_NODE) return true;
      if (node.nodeType !== Node.ELEMENT_NODE ||
          (node !== heading && !inline.test(node.tagName)) ||
          node.matches(skip) || !visible(node) || node.shadowRoot) return false;
      const style = getComputedStyle(node);
      // Only opaque sRGB computed colors are in this conservative profile.
      if (![style.color,style.webkitTextFillColor].every(c => /^rgb\(\d+, \d+, \d+\)$/.test(c)) ||
          style.textIndent !== '0px' || style.overflowX !== 'visible' || style.overflowY !== 'visible' ||
          parseFloat(style.fontSize) < 1 || style.opacity !== '1' ||
          style.textTransform !== 'none' || style.position === 'absolute' || style.position === 'fixed' ||
          style.clipPath !== 'none' || style.maskImage !== 'none' || style.transform !== 'none' ||
          style.filter !== 'none' || style.clip !== 'auto') return false;
      for (const pseudo of ['::before','::after']) {
        if (!['none','normal'].includes(getComputedStyle(node,pseudo).content)) return false;
      }
      for (let child = node.firstChild; child; child = child.nextSibling) {
        if (!read(child)) return false;
      }
      return true;
    }
    if (!read(heading)) return null;
    const value = parts.join('');
    return value.trim() && encoder.encode(value).length <= maxBytes ? value : null;
  }

  function scan() {
    if (doc !== document || location.href !== href || doc.defaultView !== window || window.top !== window || window.length !== 0 ||
        document.visibilityState !== 'visible' || doc.designMode === 'on' ||
        !doc.body || typeof Element.prototype.checkVisibility !== 'function') return null;
    const elements = [], labels = [];
    let inspected = 0, current = null, closest = -Infinity;
    // Walk without materializing an unbounded NodeList; never enter forms,
    // editing hosts, embedded documents, or shadow trees.
    const walk = doc.createTreeWalker(doc.body, NodeFilter.SHOW_ELEMENT, {
      acceptNode(n) {
        if (++inspected > maxNodes) throw new RangeError();
        return n.matches(skip) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT;
      }
    });
    if (doc.body.closest(skip)) return null;
    try {
      let h;
      while ((h = walk.nextNode())) {
        if (!/^H[1-6]$/.test(h.tagName)) continue;
        // checkVisibility can omit offscreen content-visibility:auto subtrees.
        // Never treat the remaining prefix as a complete outline.
        let ancestor = h, depth = 0, uncertain = false;
        while (ancestor) {
          if (++depth > 64) return null;
          const s = getComputedStyle(ancestor);
          if (s.contentVisibility === 'auto') return null;
          if (s.opacity !== '1' || s.clip !== 'auto' || s.clipPath !== 'none' || s.maskImage !== 'none' ||
              s.transform !== 'none' || s.filter !== 'none' ||
              (ancestor !== doc.body && ancestor !== doc.documentElement &&
              (s.overflowY !== 'visible' || s.overflowX !== 'visible'))) uncertain = true;
          ancestor = ancestor.parentElement;
        }
        if (!visible(h)) continue;
        const r = h.getBoundingClientRect();
        if (r.width <= 0 || r.height <= 0) continue;
        if (uncertain || r.right <= 0 || r.left >= innerWidth || elements.length >= maxHeadings) return null;
        const text = label(h);
        if (text == null) return null;
        // Last eligible heading above the reading line; never a fraction of
        // page height, and never choose the first heading below the viewport.
        if (r.top <= Math.min(64, innerHeight/4) && r.top > closest) {
          closest = r.top; current = labels.length;
        } else if (r.top === closest) current = null;
        labels.push(text); elements.push(h);
      }
    } catch { return null; }
    return {elements,labels,current};
  }

  const unchanged=(fresh,saved)=>!!fresh&&fresh.elements.length===saved.elements.length&&
    fresh.elements.every((n,i)=>n===saved.elements[i]&&fresh.labels[i]===saved.labels[i]);
  return Object.freeze({
    capture(id) {
      if (typeof id !== 'string' || !/^[1-9][0-9]{0,19}$/.test(id) || BigInt(id) <= highest) return null;
      highest = BigInt(id); last = applied = null;
      const s = scan();
      if (!s) return null;
      last = { id, elements:s.elements, labels:s.labels.slice(), current:s.current };
      return {labels:s.labels, current:s.current};
    },
    advance(id,index) {
      if (!last || last.id!==id) return 'refused';
      const saved=last; last=null;
      if (!Number.isSafeInteger(index)||index<0||index>=saved.elements.length) return 'refused';
      const fresh=scan();
      if (!unchanged(fresh,saved)||fresh.current!==saved.current) return 'refused';
      // scrollIntoView can be clamped or redirected by the layout. Confirm the
      // reading line actually reached the requested section, not merely dispatch.
      saved.elements[index].scrollIntoView({block:'start',inline:'nearest',behavior:'instant'});
      const result=scan();
      if(!unchanged(result,saved)||result.current!==index)return 'unconfirmed';
      applied={id,index,saved};return 'confirmed';
    },
    sectionAt(id,index) {
      if(!applied||id!==applied.id||index!==applied.index)return false;
      const record=applied;applied=null;
      const fresh=scan();return unchanged(fresh,record.saved)&&fresh.current===index;
    },
    scroll(id,index) {
      if (!last || last.id !== id) return false;
      const saved = last; last = null;
      if (!Number.isSafeInteger(index) || index < 0 || index >= saved.elements.length) return false;
      const fresh = scan();
      if (!fresh || fresh.elements.length !== saved.elements.length ||
          fresh.elements.some((n,i) => n !== saved.elements[i] || fresh.labels[i] !== saved.labels[i])) return false;
      saved.elements[index].scrollIntoView({block:'start',inline:'nearest',behavior:'instant'});
      return true;
    }
  });
})()
