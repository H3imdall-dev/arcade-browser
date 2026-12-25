// The frame's open menu, drawn in a layer above the page. The frame keeps the real menu (hidden) and does the work:
// a click here is passed back as the clicked element's place in the menu, and the frame clicks its own copy.
'use strict';
(function () {
  // (Each window has its own layer: it answers that window's frame only, pop.html?c=<frame>.)
  const T = window.__TAURI__;
  const me = T.webview.getCurrentWebview();
  const frame = new URLSearchParams(location.search).get('c') || 'chrome';
  const emit = (e, payload) => T.event.emitTo(frame, e, payload);
  const listen = (e, h) => me.listen(e, h);
  const p = document.getElementById('p');
  listen('pop-html', ({ payload }) => {
    if (payload.css != null) {
      let s = document.getElementById('theme');
      if (!s) { s = document.createElement('style'); s.id = 'theme'; document.head.append(s); }
      s.textContent = payload.css;
    }
    p.className = 'pop ' + (payload.cls || '');
    p.innerHTML = payload.html || '';
    p.scrollTop = 0;
  });
  // (The address bar's suggestions are taken at the press: the layer may close before it is let go.)
  p.addEventListener('mousedown', (e) => { if (p.classList.contains('suggest')) pick(e); });
  p.addEventListener('click', (e) => { if (!p.classList.contains('suggest')) pick(e); });
  function pick(e) {
    const all = [...p.querySelectorAll('*')];
    const el = e.target.closest('button,[data-m],[data-chain]') || e.target;
    // (Copy address: the click here is the user's, so the clipboard takes it here.)
    if (el.dataset && el.dataset.copy) navigator.clipboard.writeText(el.dataset.copy).catch(() => {});
    emit('pop-click', { i: all.indexOf(el) });
  }
  // Clicked elsewhere (the page, the frame) or Esc: the menu closes.
  window.addEventListener('blur', () => emit('pop-close', {}));
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape') emit('pop-close', {}); });
  emit('pop-ready', { label: me.label });
})();
