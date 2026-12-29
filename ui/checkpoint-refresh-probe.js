// Invoked on the selected top-level document only after an explicit click.
// Return one boolean. Never collect notes, field values, HTML, or scroll.
(expected => {
  if (window !== top || location.href !== expected || document.readyState !== 'complete') return false;
  if (document.querySelector('input,textarea,select,[contenteditable]')) return false;
  return Array.isArray(window.__liteRustReleasePosition?.());
})
