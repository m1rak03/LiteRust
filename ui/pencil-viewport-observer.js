// Private CDP isolated world only; no DOM writes, page IPC, global mouse or
// keyboard listeners, text, screenshot, fetch, scroll, or app authorization.
// The returned object and symbol live only in this unique isolated world.
((name, source) => {
  const key = Symbol.for(name);
  if (Object.prototype.hasOwnProperty.call(globalThis, key) ||
      typeof globalThis[name] !== 'function' || window !== window.top ||
      document.visibilityState !== 'visible' || location.href !== source ||
      !window.visualViewport) throw new Error('Unavailable');
  const signal = globalThis[name].bind(globalThis);
  let epoch = 0, disposed = false;
  const bindings = [
    [document, 'scroll'], [window, 'scroll'], [window, 'resize'],
    [window, 'pagehide'], [window, 'pageshow'], [document, 'visibilitychange'],
    [document, 'freeze'], [window.visualViewport, 'scroll'], [window.visualViewport, 'resize']
  ];
  function invalidate() {
    if (disposed) return;
    epoch = Math.min(Number.MAX_SAFE_INTEGER, epoch + 1);
    // Report at most once per lease. The counter stays advanced even if the
    // receiver reports late or the browser-side binding call throws.
    if (epoch === 1) { try { signal('1'); } catch {} }
  }
  const options = { capture: true, passive: true };
  function dispose() {
    if (disposed) return true;
    disposed = true;
    for (const [target, kind] of bindings) target.removeEventListener(kind, invalidate, true);
    if (globalThis[key] === api) delete globalThis[key];
    return true;
  }
  const api = Object.freeze({
    async sample() {
      // Scroll tasks for a rendered frame precede its animation callbacks.
      // Do NOT treat equal positions as proof of no intervening change. This is
      // bounded by the host deadline and is still not a universal scroll proof:
      // e.g. non-composed shadow-root events need separate validation.
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const v = visualViewport;
      return { epoch, visible: !disposed && document.visibilityState === 'visible',
        document: !disposed && window === window.top && location.href === source && !!v,
        inner: [innerWidth, innerHeight],
        client: [document.documentElement.clientWidth, document.documentElement.clientHeight],
        scroll: [scrollX, scrollY],
        visual: v ? [v.pageLeft,v.pageTop,v.width,v.height,v.offsetLeft,v.offsetTop,v.scale] : [],
        ratio: devicePixelRatio };
    },
    dispose
  });
  Object.defineProperty(globalThis, key, {value: api, configurable: true});
  try {
    for (const [target, kind] of bindings) target.addEventListener(kind, invalidate, options);
  } catch (error) { dispose(); throw error; }
  return api;
})
