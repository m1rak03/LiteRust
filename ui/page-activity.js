(() => {
  'use strict';
  let edited = false;
  for (const type of ['beforeinput', 'input', 'change']) {
    window.addEventListener(type, event => {
      if (event.isTrusted) edited = true;
    }, { capture: true, passive: true });
  }
  // Smart Close reuses the marker, never the release probe below (it compares
  // control values). No observed event is not proof of a clean form: other
  // frames, scripts or editors can hold state a top-level listener cannot see.
  Object.defineProperty(window, '__liteRustCloseActivity', {
    value: () => edited ? 'edited' : 'unknown',
    configurable: false,
    writable: false
  });
  Object.defineProperty(window, '__liteRustReleasePosition', {
    value() {
      // Cross-origin documents and shadow components can hide their state.
      if (edited || document.readyState !== 'complete' ||
          window.onbeforeunload || document.designMode === 'on' ||
          document.querySelector('iframe, frame, portal, fencedframe, embed, object, canvas')) return null;
      const tree = document.createTreeWalker(document, NodeFilter.SHOW_ELEMENT);
      let inspected = 0;
      while (tree.nextNode()) {
        const element = tree.currentNode;
        if (++inspected > 12000 || element.shadowRoot || element.localName.includes('-')) return null;
      }
      for (const media of document.querySelectorAll('video, audio')) {
        if (!media.paused && !media.ended) return null;
      }
      let rangeDefault, colorDefault;
      for (const field of document.querySelectorAll('input, textarea, select')) {
        if (field instanceof HTMLSelectElement) {
          if ([...field.options].some(option => option.selected !== option.defaultSelected) &&
              (field.multiple || field.selectedIndex !== 0 || field.querySelector('[selected]'))) return null;
        } else if (field.type === 'checkbox' || field.type === 'radio') {
          if (field.checked !== field.defaultChecked) return null;
        } else if (field.value !== field.defaultValue) {
          // A classic sRGB colour input canonicalizes its markup value (an
          // omitted default is black). Compare like-for-like, without relaxing
          // the guard for extended colour spaces or touching the live field.
          if (field.type === 'color' && !field.hasAttribute('alpha') && !field.hasAttribute('colorspace')) {
            if (!colorDefault) {
              colorDefault = document.createElement('input');
              colorDefault.type = 'color';
            }
            colorDefault.defaultValue = field.defaultValue;
            if (field.value !== colorDefault.value) return null;
            continue;
          }
          if (field.type !== 'range') return null;
          // The raw default can be empty, clamped or step-rounded. Let the
          // browser normalize it on one detached control, never on the page.
          if (!rangeDefault) {
            rangeDefault = document.createElement('input');
            rangeDefault.type = 'range';
          }
          rangeDefault.min = field.min;
          rangeDefault.max = field.max;
          rangeDefault.step = field.step;
          rangeDefault.defaultValue = field.defaultValue;
          if (field.value !== rangeDefault.value) return null;
        }
      }
      return [Math.round(window.scrollX), Math.round(window.scrollY)];
    },
    configurable: false,
    writable: false
  });
})();
