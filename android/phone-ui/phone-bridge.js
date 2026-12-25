// What the frame (ui/app.js) uses of Tauri, over the phone app: commands go to it (Main.kt), its news comes to __ev.
'use strict';
window.PHONE = true;
(function () {
  const wait = new Map(), hear = {};
  let n = 0, held = [];
  __frame.onmessage = (e) => {
    const m = JSON.parse(e.data), w = wait.get(m.id);
    if (!w) return;
    wait.delete(m.id);
    // (Answers wait until the whole frame is there: app.js asks its first questions before phone.js has run.)
    const give = () => ('err' in m ? w[1](m.err) : w[0](m.ok));
    if (held) held.push(give); else give();
  };
  const invoke = (cmd, args) => {
    // (A menu is drawn in the frame itself here: there is no layer above it.)
    if (cmd === 'pop_show') return Promise.reject('none');
    if (cmd === 'pop_hide') return Promise.resolve();
    if (cmd === 'background_set') { __ev('background', args.on); return Promise.resolve(); }
    return new Promise((ok, no) => { const id = ++n; wait.set(id, [ok, no]); __frame.postMessage(JSON.stringify({ id, cmd, args: args || {} })); });
  };
  window.__ev = (name, payload) => { for (const f of hear[name] || []) f({ payload }); };
  window.phoneReady = () => { const h = held; held = null; h.forEach((f) => f()); return invoke('phone_ready'); };
  const none = () => Promise.resolve();
  window.__TAURI__ = {
    core: { invoke },
    event: { listen: (name, f) => { (hear[name] = hear[name] || []).push(f); return none(); }, emit: none },
    window: { getCurrentWindow: () => ({ minimize: none, toggleMaximize: none, close: none, isMaximized: () => Promise.resolve(false), onResized: none }) },
  };
  Object.defineProperty(navigator, 'clipboard', { value: { writeText: (text) => invoke('phone_copy', { text: String(text) }) } });
})();
