// The frame's approval sheets, drawn over the top right of the page. The frame keeps the real sheets (hidden) and does
// the work: a click here is passed back as the clicked element's place in the sheets, as is what is typed (the
// wallet's password) and Enter, and the frame acts on its own copy.
'use strict';
(function () {
  // (Each window has its own layer: it answers that window's frame only, sheet.html?c=<frame>.)
  const T = window.__TAURI__;
  const me = T.webview.getCurrentWebview();
  const frame = new URLSearchParams(location.search).get('c') || 'chrome';
  const emit = (e, payload) => T.event.emitTo(frame, e, payload);
  const s = document.getElementById('s');
  const place = (el) => [...s.querySelectorAll('*')].indexOf(el);
  const keyOf = (f) => f.dataset.pw || f.id || '';
  me.listen('sheet-html', ({ payload }) => {
    if (payload.css != null) {
      let t = document.getElementById('theme');
      if (!t) { t = document.createElement('style'); t.id = 'theme'; document.head.append(t); }
      t.textContent = payload.css;
    }
    // The frame draws the sheets again (a button wakes once read, an error to show): what was typed stays.
    const kept = {};
    s.querySelectorAll('input').forEach((f) => { if (keyOf(f)) kept[keyOf(f)] = f.type === 'checkbox' ? f.checked : f.value; });
    const a = document.activeElement;
    const had = a && s.contains(a) && a.matches('input') ? keyOf(a) : '';
    const top = s.scrollTop;
    s.innerHTML = payload.html || '';
    s.querySelectorAll('input').forEach((f) => {
      const k = keyOf(f);
      if (k in kept) { if (f.type === 'checkbox') f.checked = kept[k]; else f.value = kept[k]; }
    });
    s.scrollTop = top;
    const back = had && [...s.querySelectorAll('input')].find((f) => keyOf(f) === had);
    if (back) back.focus();
    else if (payload.focus) { const pw = s.querySelector('[data-pw]'); if (pw) pw.focus(); }
  });
  s.addEventListener('click', (e) => {
    const el = e.target.closest('button,a,[data-act]');
    if (!el || el.disabled) return;
    e.preventDefault();
    emit('sheet-click', { i: place(el) });
  });
  const typed = (e) => { const f = e.target; if (f.matches('input,textarea,select')) emit('sheet-input', { i: place(f), value: f.value, checked: !!f.checked }); };
  s.addEventListener('input', typed);
  s.addEventListener('change', typed);
  s.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && e.target.matches('input')) { e.preventDefault(); emit('sheet-enter', { i: place(e.target) }); }
  });
  emit('sheet-ready', { label: me.label });
})();
