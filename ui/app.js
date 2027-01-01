// Arcade Browser: the frame around the pages (tabs, address bar, Web2/Web3, favourites, wallet sidebar).
'use strict';
const { invoke } = window.__TAURI__.core;
const EV = window.__TAURI__.event;
const ME = window.__TAURI__.webview && window.__TAURI__.webview.getCurrentWebview ? window.__TAURI__.webview.getCurrentWebview() : null;
// (The browser can have several windows, each with a frame like this: the engine sends each window's events to its own
// frame, and this one hears only its own and those for every frame.)
const listen = ME ? (e, h) => ME.listen(e, h) : EV.listen;
const emit = EV.emit;
const emitTo = EV.emitTo || ((to, e, p) => EV.emit(e, p));
// This frame's window: '' the first, else its number (a window a tab was dragged into: index.html?w=N).
const WIN = new URLSearchParams(location.search).get('w') || '';
/** The other windows' frames hear that a store changed (they keep their own copy of settings, favourites, history). */
const tellFrames = (name) => emit('frames-store', { name, from: ME ? ME.label : '' }).catch(() => {});
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
// (The browser's own Web3 pages: Tauri's http://web3.localhost on Windows and Android, web3://localhost on Linux,
// where this window itself is tauri://localhost.)
const W3 = location.protocol === 'tauri:' ? 'web3://localhost' : 'http://web3.localhost';
// The homepage, Arcade Web3 (on any chain): opened at every start, and a favourite by itself.
const HOME = W3 + '/';
const isHome = (u) => typeof u === 'string' && /^\/(\?|$)/.test(u.slice(W3.length)) && u.startsWith(W3);
const sameFav = (a, b) => a === b || (isHome(a) && isHome(b)) || (isInscribe(a) && isInscribe(b));
// The welcome guide (arcade://welcome), opened before it unless turned off.
const WELCOME = W3 + '/_welcome';
const isWelcome = (u) => typeof u === 'string' && u.startsWith(WELCOME);
// Inscribing (web3/inscribe.js): its own tab, and the first favourite by itself.
const INSCRIBE = W3 + '/_/inscribe';
const isInscribe = (u) => typeof u === 'string' && (u === INSCRIBE || u.startsWith(INSCRIBE + '/') || u.startsWith(INSCRIBE + '?'));
const SEARCH = 'https://duckduckgo.com/?q=';
const SIDE_W = 380;

// (The chains and what typed text says about them: chains.js, shared with the Web3 pages.)
const CHAINS = ARC.CHAINS;
const WEB3_TLDS = CHAINS.map((c) => c.key).concat(['arcade', 'pepe', 'doginals', 'drc', 'dgbt']);

const S = {
  tabs: [], // {id, label, url, title, icon, loading, mode, chain, priv}
  active: null,
  nextId: 1,
  favs: [],
  history: [],
  settings: {},
  side: null, // 'wallet' | 'history' | 'downloads' | 'settings' | 'sites' | null
  downloads: [],
  approvals: [],
  wallet: { exists: false, locked: true, tag: null },
  mesh: {},
  pop: null,
  find: false,
};

// ---------------------------------------------------------------- the look: a theme of Arcade's App Store (theme.rs)

let LOOK = { on: null, list: [], css: '' };
function wearLook(l) {
  LOOK = l;
  let s = $('theme');
  if (!s) { s = document.createElement('style'); s.id = 'theme'; document.head.append(s); }
  s.textContent = l.css;
}
async function setLook(q) {
  if (setLook.busy) return;
  setLook.busy = true;
  if (q.txid) toast('Reading the theme…', 20000);
  try {
    wearLook(await invoke('theme_set', q));
    emit('frames-look', { from: ME ? ME.label : '' }).catch(() => {});
    const t = LOOK.list.find((x) => x.id === LOOK.on);
    if (!q.forget) toast(t ? `${t.name} is on. Change it under ≡ → Mesh & settings → Look.` : 'Back to the browser’s own look.', 5000);
  } catch (e) { toast(`That theme can’t be used: ${e}`, 7000); }
  setLook.busy = false;
  renderSide();
}
/** Settings › Updates (update.rs): this version, the newest signed release on Arcade Git, Update now and (computers) the
 * auto-update switch. */
const UPD = { st: null, busy: false, msg: '' };
function ago(t) { const m = Math.round((Date.now() / 1000 - t) / 60); return m < 1 ? 'just now' : m < 60 ? m + ' min ago' : Math.round(m / 60) + ' h ago'; }
function updateHtml() {
  const u = UPD.st;
  if (!u) return `<div class="sec"><h4>Updates</h4><div class="muted">Reading…</div></div>`;
  const n = u.newer;
  let line;
  if (u.state === 'installing') line = `<div>Installing ${esc(n ? n.version : '')}… ${window.PHONE ? '' : 'The browser closes and opens again by itself.'}</div>`;
  else if (u.state === 'checking') line = '<div class="muted">Looking for a new release…</div>';
  else if (u.state === 'downloading') line = `<div>Downloading ${esc(n ? n.version : '')} over the mesh…</div>`;
  else if (n) line = `<div><b>${esc(n.version)}</b> is out, signed with the browser's release key${n.bytes ? ` (${(n.bytes / 1048576).toFixed(1)} MB)` : ''}.</div>${n.notes ? `<div class="muted">${esc(n.notes)}</div>` : ''}
      <button class="btn" data-act="updnow" ${UPD.busy ? 'disabled' : ''}>Update now</button>`;
  else if (u.checked_at && !u.error) line = `<div class="ok">✓ You're on the latest signed release</div>`;
  else line = '';
  const looking = UPD.busy && u.state === 'checking';
  return `<div class="sec"><h4>Updates</h4><div style="display:flex;align-items:center;justify-content:space-between;gap:10px"><div>Arcade Browser <b>${esc(u.version)}</b></div>
    <button class="btn" data-act="updcheck" ${looking ? 'disabled' : ''} style="min-width:110px">${looking ? 'Looking…' : 'Check now'}</button></div>
    ${line}
    ${u.error ? `<div class="err">Couldn't look: ${esc(u.error)}</div>` : ''}
    ${UPD.msg ? `<div class="muted">${esc(UPD.msg)}</div>` : ''}
    ${u.checked_at ? `<div class="muted">Looked ${ago(u.checked_at)}.</div>` : ''}
    ${u.can_auto ? `<label class="muted"><input type="checkbox" id="s_autoup" ${u.auto ? 'checked' : ''}> Update by itself: install new signed releases without asking</label>
      <div class="muted">Off: you're asked before each update is installed. On: it waits until no inscription is going out, then the browser closes and opens again with your tabs.</div>` : ''}
    <div class="muted">Releases come from ${esc(u.repo)} on Arcade Git, read over the mesh. Only a release signed with the browser's release key and newer than this one is used, and each file is checked before it is opened.${window.PHONE ? ' Android shows its own Update screen, and only takes an update signed with the same key as this app.' : ''}</div></div>`;
}
async function loadUpdate(check) {
  try {
    if (check) { UPD.busy = true; UPD.msg = ''; if (UPD.st) UPD.st.state = 'checking'; if (S.side === 'settings') renderSide(); }
    UPD.st = await invoke(check ? 'update_check' : 'update_state');
  } catch (e) { UPD.msg = String(e); }
  UPD.busy = false;
  if (S.side === 'settings') renderSide();
}
async function updateNow() {
  UPD.busy = true; UPD.msg = '';
  if (UPD.st) UPD.st.state = 'downloading';
  renderSide();
  try {
    const r = await invoke('update_now');
    if (r.apk) {
      const how = await invoke('phone_install', { path: r.apk });
      UPD.msg = how === 'allow' ? 'Allow "Install unknown apps" for Arcade Browser, come back, and press Update now again.' : 'Android\'s installer is open: press Update there.';
    } else if (r.saved) UPD.msg = `Saved in Downloads: ${r.saved}. Open it to install (it asks for this computer's password).`;
    else if (r.installing) UPD.msg = 'Installing. The browser closes and opens again by itself.';
  } catch (e) { UPD.msg = String(e); }
  UPD.busy = false;
  await loadUpdate(false);
}
listen('update', async ({ payload: p }) => {
  // A new signed release, downloaded: installed only when the user says so (security review AB-11).
  if (p.state === 'ask') {
    loadUpdate(false);
    if (await ask(`Arcade Browser ${p.version} is ready`, `A new release, signed with the browser's release key ✓, has been downloaded.\n\nInstall it now? The browser closes and opens again with your tabs.`, 'Install now')) updateNow();
    return;
  }
  if (p.state === 'ready') toast(`Arcade Browser ${p.version} downloaded. It installs once no inscription is going out.`, 8000);
  if (p.state === 'soon') toast(`Arcade Browser ${p.version} installs in ${p.in} seconds: the browser closes and opens again with your tabs. Untick "Update by itself" in Settings to stop it.`, 15000);
  if (p.state === 'installing') toast(`Installing Arcade Browser ${p.version}…`, 15000);
  loadUpdate(false);
});

/** Settings › Connect the node's wallet: Login with ARCADE ID (arcadeid.rs). The browser never reads the node's 12
 * words: it pairs with the Arcade app on this computer, as a website does with ARCADE ID, and the app asks its user to
 * approve the one thing signed (the proof of the @name for this browser). */
const AID = { st: null, code: null, busy: false, msg: '', timer: null };
function arcadeIdHtml(nw, a) {
  a = AID.st || a || {};
  const was = nw && nw.was_on ? `<div class="muted">"Use my node's wallet" was on before this update. It's gone: the browser doesn't read your node's 12 words any more. Log in with ARCADE ID below instead.</div>` : '';
  let body;
  if (a.paired) {
    body = `<div>Logged in with ARCADE ID as <b>@${esc(a.tag || '')}</b>${a.home && a.home.address ? ` <span class="muted mono">(${esc(a.home.address)})</span>` : ''}.</div>
      ${a.proven ? `<div class="ok">✓ @${esc(a.tag || '')} is proven to arcades from this browser</div>` : `<div class="muted">To use @${esc(a.tag || '')} on the mesh, the Arcade app signs a proof for this browser once. It shows it to you first.</div>
      <button class="btn" data-act="aidprove" ${AID.busy ? 'disabled' : ''}>${AID.busy ? 'Approve it in the Arcade app…' : `Prove @${esc(a.tag || '')} (approve in the Arcade app)`}</button>`}
      <button class="btn grey" data-act="aidout">Log out</button>
      <div class="muted">Payments, inscriptions and signatures for websites still use this browser's own wallet.</div>`;
  } else if (AID.code) {
    body = `<div>In the Arcade app, open <b>ARCADE ID</b> and paste this code where it takes a code from a site:</div>
      <textarea class="field mono" readonly rows="3" id="aid_code">${esc(AID.code.code)}</textarea>
      <button class="btn grey" data-act="aidcopy">Copy the code</button> <button class="btn grey" data-act="aidcancel">Cancel</button>
      <div>Check the app shows <b>${esc(AID.code.number)}</b> and the name <b>arcade-browser.localhost</b>, then send it there. Waiting for the app…</div>`;
  } else {
    body = `<div class="muted">The Arcade app's web address on this computer</div>
      <input class="field mono" id="aid_node" placeholder="127.0.0.1:8420" value="${esc((a.node) || '')}">
      <button class="btn" data-act="aidstart" ${AID.busy ? 'disabled' : ''}>Login with ARCADE ID</button>`;
  }
  return `<div class="sec"><h4>Connect the node's wallet</h4>${was}
    <div class="muted">Login with ARCADE ID uses the @name of your Arcade account without the browser ever holding its 12 words: they stay in the Arcade app, and the app asks you before it signs anything.</div>
    ${body}${AID.msg ? `<div class="muted">${esc(AID.msg)}</div>` : ''}</div>`;
}
async function aidLoad() { try { AID.st = await invoke('arcade_id_state'); } catch (e) { AID.msg = String(e); } if (S.side === 'settings') renderSide(); }
function aidWait() {
  clearInterval(AID.timer);
  AID.timer = setInterval(async () => {
    try {
      const r = await invoke('arcade_id_poll');
      if (r.state === 'waiting') return;
      clearInterval(AID.timer); AID.code = null;
      if (r.state === 'paired') { AID.msg = `Paired with the Arcade app as @${r.tag}.`; await aidLoad(); return aidProve(); }
    } catch (e) { clearInterval(AID.timer); AID.code = null; AID.msg = String(e); }
    await aidLoad();
  }, 2000);
}
async function aidProve() {
  AID.busy = true; AID.msg = 'The Arcade app is showing what it would sign: approve it there.'; renderSide();
  try { const r = await invoke('arcade_id_prove'); AID.msg = r && r.proven ? '' : (r && r.why) || ''; } catch (e) { AID.msg = String(e); }
  AID.busy = false;
  await aidLoad();
}

function lookHtml() {
  const row = (id, name, c, more) => `<div class="look"><span class="sw"><i style="background:${c[0]}"></i><i style="background:${c[1]}"></i><i style="background:${c[2]}"></i></span><span class="grow">${esc(name)}</span>${LOOK.on === id ? '<span class="ok">✓ on</span>' : `<button class="btn grey" data-act="look" data-id="${esc(id || '')}">Use</button>`}${more}</div>`;
  const dark = matchMedia('(prefers-color-scheme: dark)').matches;
  return `<div class="sec"><h4>Look</h4>${row(null, 'Arcade Browser (its own)', ['#0f0e1a', '#181628', '#ffc42e'], '')}${LOOK.list.map((t) => { const c = t.colors[dark ? 'dark' : 'light']; return row(t.id, t.name, [c.bg, c.panel, c.accent], `<button class="icon" data-act="lookoff" data-id="${esc(t.id)}" title="Remove it from this list">✕</button>`); }).join('')}
      <div class="muted" style="margin:8px 0">Themes of the App Store change this browser's colours, font, corners and icons. A theme with a light and a dark version follows Windows. What asks for your approval always keeps the browser's own look.</div><button class="btn grey" data-act="themes">Find themes in the App Store</button></div>`;
}

// ---------------------------------------------------------------- helpers

/** Where a notice shows: inside the side panel while it is open (in the middle it sits behind the page). */
function toastPlace() { const el = $('toast'); if (el) el.classList.toggle('inside', !!S.side || (!!window.PHONE && S.approvals.length > 0)); }
function toast(t, ms = 3500) {
  const el = $('toast');
  el.textContent = t;
  toastPlace();
  el.hidden = false;
  clearTimeout(toast.t);
  toast.t = setTimeout(() => (el.hidden = true), ms);
}
const cur = () => S.tabs.find((t) => t.id === S.active);
const chainOf = (k) => CHAINS.find((c) => c.key === k) || CHAINS[0];

/** The address bar's form of a page's address. */
/** A tab's name until its page gives a title: the site's host (a Web3 address as shown). */
function siteName(url) {
  if (!url || url.startsWith(W3)) return shown(url);
  try { const u = new URL(url); return u.host.replace(/^www\./, '') || decodeURIComponent(u.pathname.split('/').pop()) || url; } catch (e) { return url; }
}
const pageOf = (url) => String(url || '').split('#')[0];
function shown(url) {
  if (!url) return '';
  if (!url.startsWith(W3)) return url;
  const p = decodeURIComponent(url.slice(W3.length));
  if (p.startsWith('/_welcome')) return 'arcade://welcome';
  if (p.startsWith('/_test/')) return 'web3://test/' + p.split('/').slice(3).join('/');
  let m;
  if ((m = p.match(/^\/site\/([^/]*)\/([^/]+)\/?(.*)$/))) return 'web3://' + (m[1] ? m[1] + '/' : '') + m[2] + (m[3] ? '/' + m[3] : '');
  if ((m = p.match(/^\/_\/(address|tx|block|token)\/([^/]+)\/([^/?]+)/))) return `web3://${m[2]}/${m[1] === 'token' ? '$' + m[3] : m[3]}`;
  if ((m = p.match(/^\/_\/inscription\/([^/?]+)/))) return `web3://inscription/${m[1]}`;
  if ((m = p.match(/^\/_\/tag\/([^/?]+)/))) return `@${m[1]}`;
  if ((m = p.match(/^\/content\/([^/?]+)/))) return `web3://content/${m[1]}`;
  if ((m = p.match(/^(?:\/_)?\/app\/([^/]+)\/([^/?]+)/))) return `web3://app/${m[1]}/${m[2]}`;
  if (p.startsWith('/_/store')) return 'web3://store';
  if ((m = p.match(/^\/_\/code(\/[^?]+)?/))) return 'web3://code' + (m[1] || '');
  if (p === '/' || p.startsWith('/?')) return 'web3://';
  return 'web3:/' + p;
}

/** The bar's text for a tab: in Web3, what comes after the fixed "web3://" in front of it. */
function barText(t) {
  const s = t ? shown(t.url) : '';
  return t && t.mode === 'web3' ? s.replace(/^web3:\/\//i, '') : s;
}
/** Typed in Web3 (after the fixed "web3://"): a web2 address or a scheme of its own stays as typed; the rest is web3://… */
function web3Typed(q) {
  q = q.trim();
  if (!q || /^[a-z][a-z0-9+.-]*:/i.test(q) || /^localhost(:\d+)?(\/.*)?$/i.test(q)) return q;
  const tld = (q.match(/^[a-z0-9-]+(?:\.[a-z0-9-]+)*\.([a-z0-9]+)(?::\d+)?(\/.*)?$/i) || [])[1];
  if (tld && /^[a-z]{2,}$/i.test(tld) && !WEB3_TLDS.includes(tld.toLowerCase()) && !/\s/.test(q)) return q;
  return 'web3://' + q;
}
/** The fixed "web3://" in the bar: shown in Web3, gone while a web2 address or another scheme is typed. */
function w3pre() {
  let p = $('w3pre');
  if (!p) { p = document.createElement('span'); p.id = 'w3pre'; p.textContent = 'web3://'; $('url').before(p); p.onclick = () => $('url').focus(); }
  const t = cur(), v = $('url').value.trim();
  // (Hidden when what is in the bar is a web2 address, has its own scheme, or already says web3:// itself.)
  p.hidden = !(t && t.mode === 'web3') || (!!v && !web3Typed(v).startsWith('web3://')) || /^web3:/i.test(v);
}

// ---------------------------------------------------------------- which chain?
// What is typed can be on more than one chain: each that could have it is asked at once (a few seconds at most each);
// one that has it opens at once, several are offered under the address bar, none is said.
const LOOK_MS = 8000;
const lookChains = (ix) => CHAINS.filter((c) => c.key !== 'arc' && (!c.test || S.settings.testnets) && (!ix || (c.ix || '').split(' ').includes(ix))).map((c) => c.key);
async function chainsWith(keys, cmd, req) {
  const within = (p) => Promise.race([p, new Promise((_, no) => setTimeout(() => no(new Error('slow')), LOOK_MS))]);
  const r = await Promise.allSettled(keys.map((k) => within(invoke('mesh_x', { chain: k, cmd, req: Object.assign({ chain: k }, req) })).then(() => k)));
  return r.filter((x) => x.status === 'fulfilled').map((x) => x.value);
}
/** `keys`: the chains it is on. One: opened in tab `t`. Several: a menu under the address bar. False when none. */
function pickChain(t, what, keys, url) {
  if (!keys.length) return false;
  if (!t || !S.tabs.includes(t)) return true;
  if (keys.length === 1) { t.chain = keys[0]; go(url(keys[0]), t); return true; }
  S.picking = { t, url };
  // (The address bar lets go first: its suggestions close and the menu takes their place.)
  if (document.activeElement === $('url')) $('url').blur();
  openPop('pick', $('addr'), `<div class="lab">${esc(what)}</div>` + keys.map((k) => `<button data-cpick="${esc(k)}">${coinImg(k)}${esc(chainOf(k).name)}</button>`).join(''));
  return true;
}
/** A looking toast while the chains are asked (only when it takes a moment). */
function looking(what) { const tm = setTimeout(() => toast(`Looking for ${what} on every chain…`, LOOK_MS), 400); return () => clearTimeout(tm); }

/** A transaction or inscription id: on the chains that have it. */
async function findOnChain(q) {
  const id = q.trim().toLowerCase(), ins = /i\d+$/.test(id), t = cur(), what = ins ? 'this inscription' : 'this transaction';
  setMode('web3', true);
  const done = looking(what);
  const keys = await chainsWith(lookChains(ins ? 'ord' : ''), ins ? 'explorer.inscription' : 'explorer.tx', ins ? { id } : { txid: id });
  done();
  if (!pickChain(t, `${ins ? 'This inscription' : 'This transaction'} is on more than one chain: which one?`, keys, (k) => W3 + web3path(id, k))) toast(`No chain has ${what}`, 6000);
}
/** "$tick": a ticker, on the chains whose tokens have it. */
async function findTick(q) {
  const tick = q.trim().replace(/^\$/, ''), t = cur();
  setMode('web3', true);
  const done = looking('$' + tick);
  const keys = await chainsWith(lookChains('tokens'), 'explorer.token', { tick: tick.toLowerCase() });
  done();
  if (!pickChain(t, `$${tick} is on these chains: which one?`, keys, (k) => W3 + `/_/token/${k}/${encodeURIComponent(tick.toLowerCase())}`)) toast(`No chain has the ticker $${tick}`, 6000);
}
/** A name ("heimdall.doge", "info.dogecraft", with a page after it or not): on the chains where it is claimed. */
async function findName(q) {
  const [n, ...rest] = q.trim().split('/'), name = n.toLowerCase(), t = cur();
  setMode('web3', true);
  const done = looking(name);
  const keys = await chainsWith(lookChains('names'), 'explorer.name', { name });
  done();
  if (!pickChain(t, `${name} is on these chains: which one?`, keys, (k) => W3 + sitePath(name, rest.join('/'), k))) toast(`No chain has the name ${name}`, 6000);
  return null;
}
/** An address made the same way on several chains (D… is Dogecoin's, DigiByte's and Bellscoin's): which one. */
function pickAddress(q, keys) {
  setMode('web3', true);
  pickChain(cur(), 'This address can be on these chains: which one?', keys.filter((k) => !ARC.of(k).test || S.settings.testnets), (k) => W3 + `/_/address/${k}/${q}`);
  return null;
}
/** A block number: on the home chain; with none set, which chain's block. */
function pickBlock(q) {
  setMode('web3', true);
  const h = homeChain();
  if (h) return W3 + `/_/block/${h}/${q}`;
  // Only the chains that have reached that block (each asked for it at once).
  const t = cur(), done = looking(`block ${Number(q).toLocaleString()}`);
  chainsWith(lookChains(''), 'explorer.block', { id: q }).then((keys) => {
    done();
    if (!pickChain(t, `Block ${Number(q).toLocaleString()}: which chain's?`, keys, (k) => W3 + `/_/block/${k}/${q}`)) toast(`No chain has reached block ${Number(q).toLocaleString()} yet`, 6000);
  });
  return null;
}

/** Typed text, as a page address. In Web3 mode, by what it looks like on the chosen chain. */
function resolve(q, mode, chain) {
  q = q.trim();
  if (!q) return null;
  if (/^arcade:\/\/(welcome|help)\/?$/i.test(q)) return WELCOME;
  if (/^web3:\/\/?/i.test(q)) {
    const r = q.replace(/^web3:\/\/?/i, '');
    if (!r) return W3 + '/';
    if (r === 'store') return W3 + '/_/store';
    if (/^inscribe(\/[a-z]+)?\/?$/i.test(r)) return W3 + '/_/' + r.toLowerCase().replace(/\/$/, '');
    if (/^code(\/|$)/.test(r)) return W3 + '/_/' + r;
    const on = onChain(r);
    if (on) return on;
    const [a, ...rest] = r.split('/');
    if (a === 'inscription' || a === 'content') return W3 + '/_/inscription/' + rest.join('/');
    if (a === 'app') return W3 + '/_/app/' + rest.join('/');
    if (/^[0-9a-f]{64}(i\d+)?$/i.test(r)) { findOnChain(r); return null; }
    if (/^\$[^\s/]{1,64}$/.test(r)) { findTick(r); return null; }
    if (ARC.ofAddress(r).length > 1) return pickAddress(r, ARC.ofAddress(r));
    if (bareName(r)) return findName(r);
    return W3 + web3path(r, chain);
  }
  if (/^https?:\/\//i.test(q)) { if (mode === 'web3') setMode('web2', true); return q; }
  if (/^(about|data|file):/i.test(q)) return q;
  // "doge/heimdall.doge", "pep/@name": that chain, in Web3, from either mode.
  const on = onChain(q);
  if (on) { if (mode !== 'web3') setMode('web3', true); return on; }
  const tld = (q.match(/^[a-z0-9-]+(?:\.[a-z0-9-]+)*\.([a-z0-9]+)(?::\d+)?(\/.*)?$/i) || [])[1];
  // A transaction or inscription id is on one chain only: it is looked for on each, and opened in Web3 where it is.
  if (/^[0-9a-f]{64}(i\d+)?$/i.test(q)) { findOnChain(q); return null; }
  // A $tick is always a ticker; an address that fits several chains asks which.
  if (/^\$[^\s/]{1,64}$/.test(q)) { findTick(q); return null; }
  if (ARC.ofAddress(q).length > 1) return pickAddress(q, ARC.ofAddress(q));
  if (mode === 'web3') {
    // A web2 address typed in Web3 (a domain whose ending isn't a chain's): back to Web2 by itself.
    if (tld && /^[a-z]{2,}$/i.test(tld) && !WEB3_TLDS.includes(tld.toLowerCase()) && !/\s/.test(q)) { setMode('web2', true); return 'https://' + q; }
    if (/^localhost(:\d+)?(\/.*)?$/i.test(q)) { setMode('web2', true); return 'http://' + q; }
    if (bareName(q)) return findName(q);
    return W3 + web3path(q, chain);
  }
  // Web2: an on-chain name or id is opened in Web3 by itself.
  if (tld && WEB3_TLDS.includes(tld.toLowerCase())) return findName(q);
  // A bare number: a block (the home chain's, or which chain's).
  if (/^\d{1,9}$/.test(q)) return pickBlock(q);
  // A wallet address (by how its chain makes them), an @name, a $tick or an #inscription number: in Web3, never searched.
  const addrOn = ARC.ofAddress(q);
  if (addrOn.length || /^@[a-z0-9_.-]{2,24}$/i.test(q) || /^#\d+$/.test(q)) {
    setMode('web3', true);
    return W3 + web3path(q, addrOn.length ? ARC.addressChain(q, chain) : chain);
  }
  if (/^(localhost|[\w-]+(\.[\w-]+)+)(:\d+)?(\/.*)?$/i.test(q) && !/\s/.test(q)) return 'https://' + q;
  return SEARCH + encodeURIComponent(q);
}

// "pepe/ribbit.pepe", "dgb-testnet/matrix.dgb", "ltc/": the page on the chain named first, which becomes the tab's
// chain (the menu shows it). Null when no chain is named.
function onChain(q) {
  const alone = q.match(/^([a-z][a-z _-]{1,20})\/+$/i);
  const { chain, rest } = alone ? { chain: ARC.key(alone[1]), rest: '' } : ARC.split(q);
  if (!chain) return null;
  const t = cur();
  if (t) t.chain = chain;
  return W3 + (rest ? web3path(rest, chain) : '/?chain=' + chain);
}

// A name on its own ("heimdall.doge"): the same name can be on any chain, so each is asked (findName). .mesh names
// are the mesh's own and need none.
function bareName(q) {
  const n = q.split('/')[0].toLowerCase();
  return /^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(n) && !n.endsWith('.mesh');
}
// A name site's address on the arcade: /site/<chain>/<name>/<page> (Arcade's namesites route), on the chain given.
function sitePath(name, rest, chain) {
  const n = name.toLowerCase();
  return '/site/' + encodeURIComponent(n.endsWith('.mesh') ? '' : chain || '') + '/' + n + '/' + (rest || '');
}

function web3path(q, chain) {
  if (/^@[a-z0-9_.-]+$/i.test(q)) return '/_/tag/' + q.slice(1).toLowerCase();
  if (/^\$\S+$/.test(q)) return `/_/token/${chain}/${encodeURIComponent(q.slice(1).toLowerCase())}`;
  if (/^[0-9a-f]{64}i\d+$/i.test(q)) return '/_/inscription/' + q.toLowerCase() + '?chain=' + chain;
  if (/^[0-9a-f]{64}$/i.test(q)) return `/_/tx/${chain}/${q.toLowerCase()}`;
  if (/^#\d+$/.test(q)) return '/_/inscription/' + q.slice(1) + '?chain=' + chain;
  if (/^\d+$/.test(q)) return `/_/block/${chain}/${q}`;
  if (/^[a-z0-9-]+(\.[a-z0-9-]+)+(\/.*)?$/i.test(q)) { const [n, ...p] = q.split('/'); return sitePath(n, p.join('/'), chain); }
  // (An address says which chains it can be on: not the menu's, another.)
  if (/^[a-zA-Z0-9]{25,74}$/.test(q)) return `/_/address/${ARC.addressChain(q, chain) || chain}/${q}`;
  return `/_/search/${chain}/${encodeURIComponent(q)}`;
}

// ---------------------------------------------------------------- layout

function chromeTop() {
  return $('frame').getBoundingClientRect().height;
}
let lastLayout = '';
/** The frame over the page, cut to the bar's `h` (lib.rs frame_over); 0 puts it back under the page. */
function frameOver(h) {
  if (window.PHONE) return;
  const key = h ? h + 'x' + window.innerWidth : '0';
  if (key === frameOver.key) return;
  frameOver.key = key;
  invoke('frame_over', { h }).catch(() => {});
}
function layout() {
  // (Full screen: the page has the whole screen. F10's bar drops down over it, and the page keeps its size: frameOver.)
  const top = S.full ? 0 : chromeTop();
  frameOver(S.full && S.reveal ? chromeTop() : 0);
  // (On a computer the approval sheets float over the page, drawSheets; on a phone they open the side panel.)
  // (Full screen: no side panel, the bar down or not.)
  const sideOpen = (!!S.side || (!!window.PHONE && S.approvals.length > 0)) && !S.full;
  $('side').hidden = !sideOpen;
  toastPlace();
  $('side').style.top = top + 'px';
  $('page').style.top = top + 'px';
  $('page').style.right = (sideOpen ? SIDE_W : 0) + 'px';
  $('findbar').style.top = top + 8 + 'px';
  $('findbar').style.right = (sideOpen ? SIDE_W : 0) + 20 + 'px';
  const t = cur();
  $('start').hidden = !(t && !t.label);
  // (An open menu is drawn in its own layer above the page: pop_show. The page stays where it is.)
  const left = 0, right = sideOpen ? SIDE_W : 0;
  // Developer tools docked under the page (devdock.rs): their bar, then the tools.
  const bottom = t && t.dev && !window.PHONE ? devHeight() + DEVBAR : 0;
  S.lay = { top, right, bottom };
  drawSplit(top, right, bottom);
  drawDevbar(right, bottom);
  const key = [top, left, right, bottom].join();
  if (key === lastLayout) return;
  lastLayout = key;
  invoke('layout', { top, left, right, bottom, overlay: false }).catch(() => {});
  drawSheets();
}
window.addEventListener('resize', () => { lastLayout = ''; layout(); });

// ---------------------------------------------------------------- tabs

/** The user's home chain ('' without one): the explorer opens on it, and new tabs start with it in the chain menu. */
const homeChain = () => (ARC.of(S.settings.home_chain) ? S.settings.home_chain : '');
/** The Web3 home page: the home chain's, else the tab's chain. */
const homeUrl = () => W3 + '/?chain=' + (homeChain() || (cur() ? cur().chain : 'doge'));
function setHomeChain(k) {
  S.settings.home_chain = k && ARC.of(k) ? k : '';
  if (S.settings.home_chain) { S.settings.chain = k; const t = cur(); if (t) t.chain = k; }
  saveSettings();
  render();
  toast(S.settings.home_chain ? `${chainOf(k).name} is your home chain now` : 'No home chain any more');
}

function newTab(url, opts = {}) {
  const prev = cur();
  const t = { id: S.nextId++, label: null, url: '', title: 'New tab', icon: '', loading: false, mode: opts.mode || (prev ? prev.mode : 'web2'), chain: opts.chain || homeChain() || (prev && prev.chain) || S.settings.chain || 'doge', priv: !!opts.priv };
  if (opts.at != null) S.tabs.splice(Math.max(0, Math.min(opts.at, S.tabs.length)), 0, t);
  else S.tabs.push(t);
  sortPins();
  activate(t.id);
  if (url) go(url, t);
  else setTimeout(() => $('startq').focus(), 30);
  saveSession();
  return t;
}

/** The chain menu follows the page: typed, a link, a favourite, back or forward. */
function followChain(t) {
  const k = t.url && t.url.startsWith(W3) ? ARC.ofUrl(t.url) : null;
  if (k) t.chain = k;
  else if (homeChain() && isHome(t.url)) t.chain = homeChain();
}

async function go(url, t = cur()) {
  if (!t) t = newTab();
  if (!url) return;
  t.url = url;
  t.loading = true;
  followChain(t);
  if (url.startsWith(W3) && !isWelcome(url)) t.mode = 'web3';
  else if (/^(https?|file):/i.test(url) && !url.startsWith(W3)) t.mode = 'web2';
  try {
    if (!t.label) {
      t.label = await invoke('tab_new', { url, private: t.priv });
      makeLayer();
      // Another tab was picked meanwhile: show that one, or nothing while it is still being made (never this one).
      if (S.active !== t.id) await invoke('tab_show', showArgs(cur()));
    } else {
      await invoke('tab_go', { tab: t.label, url });
    }
  } catch (e) {
    t.loading = false;
    toast(String(e));
  }
  render();
  saveSession();
}

function activate(id) {
  S.active = id;
  const t = cur();
  invoke('tab_show', showArgs(t)).catch(() => {});
  render();
}

function closeTab(id) {
  const i = S.tabs.findIndex((t) => t.id === id);
  if (i < 0) return;
  const t = S.tabs[i];
  // (Reopen closed tab, Ctrl+Shift+T: the last 10, never a private one.)
  if (t.url && !t.priv) { CLOSED.unshift({ url: t.url, mode: t.mode, chain: t.chain, at: i, pin: !!t.pin }); CLOSED.length = Math.min(CLOSED.length, 10); }
  const o = partner(t);
  if (o) { o.pair = o.side = null; }
  if (t.label) invoke('tab_close', { tab: t.label }).catch(() => {});
  S.tabs.splice(i, 1);
  // (A window a tab was dragged into closes with its last tab.)
  if (!S.tabs.length && WIN) return window.__TAURI__.window.getCurrentWindow().close();
  if (!S.tabs.length) newTab();
  else if (S.active === id) activate((o || S.tabs[Math.min(i, S.tabs.length - 1)]).id);
  else if (o && S.active === o.id) activate(o.id);
  render();
  saveSession();
}

/** Tab `t` into a window of its own, under the pointer (it follows the pointer while the button is held). */
const tabInfo = (t) => ({ url: t.url, title: t.title, icon: t.icon, mode: t.mode, chain: t.chain, priv: t.priv, zoom: t.zoom });
async function detach(t, drag = true) {
  if (detach.busy || S.tabs.length < 2) return;
  detach.busy = true;
  unpair(t);
  const info = tabInfo(t);
  try {
    await invoke('win_detach', { tab: t.label || null, info, drag });
    // The tab is the new window's now (its page moved there, it wasn't closed).
    const i = S.tabs.indexOf(t);
    if (i >= 0) {
      S.tabs.splice(i, 1);
      if (S.active === t.id) activate(S.tabs[Math.min(i, S.tabs.length - 1)].id);
    }
    render();
    saveSession();
  } catch (e) { toast(String(e)); }
  detach.busy = false;
}

function tabAct(what) {
  const t = cur();
  if (t && t.label) invoke('tab_do', { tab: t.label, what }).catch((e) => toast(String(e)));
}

// ---------------------------------------------------------------- tab menu, pins, split view, full screen

const tabById = (id) => S.tabs.find((x) => x.id === id);
/** The other half of a split view (null: not split). */
const partner = (t) => (t && t.pair != null ? tabById(t.pair) || null : null);
/** What tab_show is told for tab t: with its split view's two pages, left and right. */
function showArgs(t) {
  if (!t || !t.label) return { tab: '__none__' };
  const o = partner(t);
  if (!o || !o.label) return { tab: t.label };
  const [l, r] = t.side === 'l' ? [t, o] : [o, t];
  return { tab: t.label, pair: { left: l.label, right: r.label, ratio: l.ratio || 0.5 } };
}
/** Pinned tabs first (as they were among themselves). */
function sortPins() {
  const p = S.tabs.filter((x) => x.pin), r = S.tabs.filter((x) => !x.pin);
  S.tabs.splice(0, S.tabs.length, ...p, ...r);
}
const CLOSED = [];
function reopenTab() {
  const c = CLOSED.shift();
  if (!c) return toast('No closed tab to open again');
  const x = newTab(c.url, { at: c.at, mode: c.mode, chain: c.chain });
  if (c.pin) pinTab(x, true);
}
function pinTab(t, on) {
  if (on) unpair(t);
  t.pin = !!on;
  sortPins();
  render();
  saveSession();
}
function muteTab(t, on) {
  if (!t.label) return toast('Nothing is playing in this tab');
  invoke('tab_mute', { tab: t.label, on }).then(() => { t.muted = on; render(); }).catch((e) => toast(String(e)));
}
/** Split view ends for t (and its other half): both are tabs of their own again. */
function unpair(t) {
  const o = partner(t);
  if (!o) return;
  t.pair = t.side = o.pair = o.side = null;
  if (S.active === t.id || S.active === o.id) activate(S.active);
}
/** The page split view puts beside t: the one shown, else its neighbour (both need a page, neither pinned). */
function splitCandidate(t) {
  const ok = (x) => x && x !== t && x.label && !x.pin;
  const c = cur();
  if (ok(c)) return c;
  const i = S.tabs.indexOf(t);
  return [S.tabs[i + 1], S.tabs[i - 1]].find(ok) || null;
}
function splitWith(t) {
  const o = splitCandidate(t);
  if (window.PHONE) return; // no split view on the phone
  if (!o || !t.label) return toast('Split view needs two tabs with pages open');
  unpair(o);
  unpair(t);
  // (Side by side in the tab line: the other on the left, this one on the right.)
  S.tabs.splice(S.tabs.indexOf(t), 1);
  S.tabs.splice(S.tabs.indexOf(o) + 1, 0, t);
  o.pair = t.id; o.side = 'l'; o.ratio = 0.5;
  t.pair = o.id; t.side = 'r';
  activate(t.id);
  saveSession();
}
// The pane clicked is in focus now (lib.rs pane_focus did it, before the click could ask the wallet anything).
listen('tab-focus', ({ payload: p }) => {
  const t = S.tabs.find((x) => x.label === p.tab);
  if (!t || S.active === t.id) return;
  S.active = t.id;
  render();
});

function tabMenu(id, x, y) {
  const t = id != null ? tabById(id) : null;
  S.menuTab = t ? t.id : null;
  if (!t) return openPopAt('tabmenu', x, y, `<button data-m="t:new">New tab <kbd>Ctrl+T</kbd></button>
    <button data-m="t:reopen"${CLOSED.length ? '' : ' disabled'}>Reopen closed tab <kbd>Ctrl+Shift+T</kbd></button>`);
  const i = S.tabs.indexOf(t), o = partner(t), after = S.tabs.slice(i + 1).some((x) => !x.pin), others = S.tabs.some((x) => x !== t && !x.pin);
  const canSplit = !window.PHONE && !o && !t.pin && t.label && splitCandidate(t);
  openPopAt('tabmenu', x, y, `<button data-m="t:right">New tab to the right</button>
    ${o ? '<button data-m="t:unsplit">Separate split view</button>' : canSplit ? '<button data-m="t:split">Add tab to split view</button>' : ''}
    <button data-m="t:window"${S.tabs.length > 1 ? '' : ' disabled'}>Move tab to new window</button>
    <hr>
    <button data-m="t:reload"${t.label ? '' : ' disabled'}>Reload <kbd>Ctrl+R</kbd></button>
    <button data-m="t:dup"${t.url ? '' : ' disabled'}>Duplicate</button>
    <button data-m="t:pin">${t.pin ? 'Unpin' : 'Pin'}</button>
    <button data-m="t:mute"${t.label ? '' : ' disabled'}>${t.muted ? 'Unmute tab' : 'Mute tab'}</button>
    <button data-m="t:copy" data-copy="${esc(t.url || '')}"${t.url ? '' : ' disabled'}>Copy address</button>
    <hr>
    <button data-m="t:close">Close <kbd>Ctrl+W</kbd></button>
    <button data-m="t:others"${others ? '' : ' disabled'}>Close other tabs</button>
    <button data-m="t:rightclose"${after ? '' : ' disabled'}>Close tabs to the right</button>`);
}
function tabCmd(m) {
  const t = S.menuTab != null ? tabById(S.menuTab) : null;
  closePop();
  if (m === 'new') return newTab();
  if (m === 'reopen') return reopenTab();
  if (!t) return;
  const i = S.tabs.indexOf(t), o = partner(t);
  // (Right of a split view's left half is its right half: a new tab goes after both.)
  const next = i + 1 + (o && t.side === 'l' ? 1 : 0);
  switch (m) {
    case 'right': return newTab(null, { at: next, mode: t.mode, chain: t.chain });
    case 'dup': return newTab(t.url, { at: next, mode: t.mode, chain: t.chain, priv: t.priv });
    case 'reload': return t.label && invoke('tab_do', { tab: t.label, what: 'reload' }).catch((e) => toast(String(e)));
    case 'pin': return pinTab(t, !t.pin);
    case 'mute': return muteTab(t, !t.muted);
    case 'copy': navigator.clipboard.writeText(t.url).catch(() => {}); return toast('Address copied');
    case 'window': return detach(t, false);
    case 'split': return splitWith(t);
    case 'unsplit': unpair(t); return render();
    case 'close': return closeTab(t.id);
    case 'others': return S.tabs.filter((x) => x !== t && !x.pin).forEach((x) => closeTab(x.id));
    case 'rightclose': return S.tabs.slice(i + 1).filter((x) => !x.pin).forEach((x) => closeTab(x.id));
  }
}

/** Split view's divider and the ring round the pane in focus (gold: Web3, blue: a website), from the sums lib.rs
 * places the two pages with (panes): a divider of 8 between them and 3 round each. */
const DIVIDER = 8, GLOW = 3;
function drawSplit(top, right, bottom) {
  const t = cur(), o = partner(t), glow = $('paneglow'), bar = $('splitbar');
  if (!glow) return;
  if (!t || !o || !t.label || !o.label || window.PHONE) { glow.hidden = bar.hidden = true; return; }
  const l = t.side === 'l' ? t : o;
  const area = Math.max(120, window.innerWidth - right);
  const at = area * Math.min(0.8, Math.max(0.2, l.ratio || 0.5));
  const y = top + GLOW, h = Math.max(50, window.innerHeight - top - bottom - 2 * GLOW);
  const p = t.side === 'l' ? [GLOW, Math.max(50, at - DIVIDER / 2 - 2 * GLOW)] : [at + DIVIDER / 2 + GLOW, 0];
  if (t.side !== 'l') p[1] = Math.max(50, area - GLOW - p[0]);
  Object.assign(glow.style, { left: p[0] - GLOW + 'px', top: y - GLOW + 'px', width: p[1] + 2 * GLOW + 'px', height: h + 2 * GLOW + 'px' });
  glow.classList.toggle('w3', t.mode === 'web3');
  Object.assign(bar.style, { left: at - DIVIDER / 2 + 'px', top: top + 'px', width: DIVIDER + 'px', height: Math.max(50, window.innerHeight - top - bottom) + 'px' });
  glow.hidden = bar.hidden = false;
}

// Developer tools docked under the page (devdock.rs): the bar above them sizes them, pops them out, closes them.
const DEVBAR = 28;
const devHeight = () => Math.max(120, Math.min(S.devH || 320, window.innerHeight - chromeTop() - 160));
function drawDevbar(right, bottom) {
  const b = $('devbar');
  if (!b) return;
  b.hidden = !bottom;
  if (bottom) Object.assign(b.style, { top: window.innerHeight - bottom + 'px', right: right + 'px' });
}
listen('devtools', ({ payload: p }) => {
  const t = S.tabs.find((x) => x.label === p.tab);
  if (!t) return;
  t.dev = !!p.docked;
  lastLayout = '';
  render();
});

/** Full screen: 'f11', or 'page' (a game's or video's own button); null: not. The bar comes down with F10. */
function setFull(kind) {
  const was = S.full;
  S.full = kind || null;
  S.reveal = false;
  document.body.classList.toggle('full', !!S.full);
  document.body.classList.remove('reveal');
  if (!!was !== !!S.full) invoke('win_full', { on: !!S.full }).catch(() => {});
  if (S.full && !was) fsNote();
  if (!S.full && S.pop === 'fsnote') closePop();
  // (Left with F11 while a page was full screen: the page leaves its own full screen too.)
  if (!S.full && was === 'page') { const t = cur(); if (t && t.label) invoke('tab_do', { tab: t.label, what: 'exitfull' }).catch(() => {}); }
  lastLayout = '';
  render();
}
function fsNote() {
  openPopAt('fsnote', (window.innerWidth - 560) / 2, 14, '<div>Full screen · press <b>F11</b> to exit · <b>F10</b> shows the tabs and address bar</div>', true);
  clearTimeout(fsNote.t);
  fsNote.t = setTimeout(() => { if (S.pop === 'fsnote') closePop(); }, 3000);
}
function reveal() {
  if (!S.full) return;
  S.reveal = !S.reveal;
  if (S.pop === 'fsnote') closePop();
  document.body.classList.toggle('reveal', S.reveal);
  lastLayout = '';
  render();
}
listen('tab-full', ({ payload: p }) => {
  const t = S.tabs.find((x) => x.label === p.tab);
  if (!t || t.id !== S.active) return;
  if (p.on && !S.full) setFull('page');
  else if (!p.on && S.full === 'page') setFull(null);
});

let saveT = null;
function saveSession() {
  clearTimeout(saveT);
  saveT = setTimeout(() => {
    const tabs = S.tabs.filter((t) => !t.priv && t.url).map((t) => ({ url: t.url, mode: t.mode, chain: t.chain, ...(t.pin ? { pin: true } : {}) }));
    invoke('store_put', { name: WIN ? 'session-' + WIN : 'session', value: { tabs, active: S.tabs.filter((t) => !t.priv && t.url).findIndex((t) => t.id === S.active) } }).catch(() => {});
  }, 600);
}

// ---------------------------------------------------------------- rendering

// Arcades are shown by their name and version, never by their address (an IP is the operator's home).
function arcadeName(m) { return m.local ? 'your own arcade' : 'an arcade'; }
function noAddr(s) {
  return String(s).replace(/wss?:\/\/[^\s:]+(\/\S*)?/gi, 'an arcade').replace(/\[?[0-9a-f:.]*[0-9a-f]\]?:\d{2,5}/gi, 'an arcade').replace(/\b\d{1,3}(\.\d{1,3}){3}\b/g, 'an arcade');
}

function setMode(m, silent) {
  const t = cur();
  if (t) t.mode = m;
  if (silent) toast(m === 'web3' ? 'Switched to Web3: that is on a chain' : 'Switched to Web2: that is a website');
  render();
}

// A picture of the page's own (a Web3 page's is on a chain, and comes over the mesh) is shown once it has loaded.
const PICS = new Map();
function picOk(src) {
  if (!PICS.has(src)) {
    PICS.set(src, false);
    const i = new Image();
    i.onload = () => { if (i.naturalWidth) { PICS.set(src, true); render(); } };
    i.onerror = () => setTimeout(() => PICS.delete(src), 30000);
    i.src = src;
  }
  return PICS.get(src);
}
const coinPic = (k) => 'coins/' + k + (/^btc/.test(k) ? '.svg' : '.png');
const coinImg = (k) => `<img class="coin" src="${coinPic(k)}" alt="">`;
/** A Web3 address's picture: its chain's logo, or the browser's (the homepage, the App Store, a @name, the guide). */
function web3Pic(url) {
  const k = ARC.ofUrl(url);
  return k ? coinPic(k) : 'logo.png';
}
// (A page with no icon of its own: WebView2 names /favicon.ico, which no Web3 page has.)
const ownIcon = (x) => (x.icon && !(x.url && x.url.startsWith(W3) && /\/favicon\.ico$|\/_static\//.test(x.icon)) ? x.icon : '');
function favStyle(x) {
  if (x.loading) return '';
  const w3 = x.url && x.url.startsWith(W3);
  const own = ownIcon(x);
  const src = own && (!w3 || picOk(own)) ? own : w3 ? web3Pic(x.url) : '';
  return src ? ` style="background-image:url('${esc(src)}')"` : '';
}

// A favourite's picture: a website's own icon, read from the site once and kept with the favourite (favicon.rs); an
// on-chain page's own, else its chain's logo. Until there is one: `none`.
function favPic(f, none) {
  // (Not read yet, or not by us: the icon where the site has it. One that doesn't load gives way, below.)
  const pic = f.pic || (/^https:/.test(f.icon || '') ? f.icon : '');
  if (!f.url.startsWith(W3)) return pic && !noPic.has(pic) ? `<img class="coin" src="${esc(pic)}" alt="">` : none;
  const own = f.icon && picOk(f.icon) && !noPic.has(f.icon) ? f.icon : '';
  return `<img class="coin" src="${esc(own || web3Pic(f.url))}" alt="">`;
}
/** Favourites' pictures that didn't load: the chain's logo or a letter stands in, and they're tried again in a minute. */
const noPic = new Set();
document.addEventListener('error', (e) => {
  const src = e.target && e.target.tagName === 'IMG' && e.target.classList.contains('coin') && e.target.getAttribute('src');
  if (!src || noPic.has(src) || !S.favs.some((f) => f.icon === src || f.pic === src)) return;
  noPic.add(src);
  render();
  setTimeout(() => { noPic.delete(src); render(); }, 60000);
}, true);
const saveFavs = () => invoke('store_put', { name: 'favourites', value: S.favs }).then(() => tellFrames('favourites')).catch(() => {});
const picAsked = new Set(), picTries = new Map();
/** Gets the icon of each favourite website that has none yet: once each start, and again when a tab told its address. */
function favIcons() {
  for (const f of S.favs) {
    const k = f.url + ' ' + (f.icon || '');
    if (f.pic || !f.url.startsWith('https://') || picAsked.has(k)) continue;
    picAsked.add(k);
    invoke('fav_icon', { url: f.url, icon: f.icon || null }).then((pic) => { if (pic && !f.pic) { f.pic = pic; saveFavs(); render(); } if (!pic) again(); }).catch(again);
    // (Offline, or the site wouldn't say: asked again later, a few times.)
    function again() { const n = (picTries.get(k) || 0) + 1; picTries.set(k, n); if (n < 4) setTimeout(() => { picAsked.delete(k); favIcons(); }, n * 60000); }
  }
}

let tabsHtml = '', favsHtml = '', tilesHtml = '';
function render() {
  const t = cur();
  // tabs
  const tabs = S.tabs
    .map((x) => { const o = partner(x); return `<div class="tab ${x.id === S.active ? 'on' : ''} ${x.loading ? 'loading' : ''} ${x.priv ? 'private' : ''}${x.pin ? ' pin' : ''}${o ? ' paired p' + x.side + (o.id === S.active ? ' pairon' : '') + (x.mode === 'web3' ? ' w3' : '') : ''}" data-id="${x.id}" title="${esc(x.title)}${x.muted ? ' (muted)' : ''}">
      <span class="fav"${favStyle(x)}></span>${x.muted ? `<span class="mute" data-mute="${x.id}" title="Unmute this tab">🔇</span>` : ''}<span class="t">${esc(x.title || shown(x.url) || 'New tab')}</span>${x.pin ? '' : `<button class="x" data-x="${x.id}">✕</button>`}</div>`; })
    .join('');
  if (tabs !== tabsHtml) $('tabs').innerHTML = tabsHtml = tabs;
  // mode + chain
  const mode = t ? t.mode : 'web2';
  document.body.classList.toggle('web3', mode === 'web3');
  document.querySelectorAll('#mode button').forEach((b) => b.classList.toggle('on', b.dataset.m === mode));
  $('chainbox').hidden = mode !== 'web3';
  const c = chainOf(t ? t.chain : 'doge');
  if ($('chainsym').dataset.k !== c.key) { $('chainsym').dataset.k = c.key; $('chainsym').innerHTML = coinImg(c.key); }
  $('chainname').textContent = c.name;
  // address
  if (document.activeElement !== $('url')) $('url').value = barText(t);
  w3pre();
  $('url').placeholder = mode === 'web3' ? `On ${c.name}: a name (${ARC.example(c.key)}), address, txid, inscription, @name, $TICK, block…` : 'Search or type an address';
  const lock = $('lock');
  if (!t || !t.url) { lock.className = ''; lock.textContent = ''; }
  else if (isWelcome(t.url)) { lock.className = 'w3'; lock.textContent = '★ guide'; }
  else if (t.url.startsWith(W3)) { lock.className = 'w3'; lock.textContent = '⛓ ' + (t.url.includes('/site/') ? 'on-chain site' : 'web3'); }
  else if (t.url.startsWith('https:')) { lock.className = 'https'; lock.textContent = '🔒'; }
  else { lock.className = 'http'; lock.textContent = '⚠ not secure'; }
  if ($('newer')) $('newer').hidden = !(t && t.newer && !t.loading);
  $('reload').textContent = t && t.loading ? '✕' : '↻';
  $('reload').title = t && t.loading ? 'Stop' : 'Reload (F5)';
  // favourite star
  const fav = t && t.url && S.favs.some((f) => sameFav(f.url, t.url));
  $('star').textContent = fav ? '★' : '☆';
  $('star').classList.toggle('on', !!fav);
  // favourites bar
  $('favbar').classList.toggle('hide', S.settings.favbar === false);
  const favs = S.favs.length
    ? S.favs.slice(0, 40).map((f, i) => `<button data-fav="${i}" ${f.url.startsWith(W3) ? 'class="w3"' : ''} title="${esc(shown(f.url))}">${favPic(f, '☆')} <span>${esc(f.title || shown(f.url))}</span></button>`).join('')
    : '<span class="empty">Your favourites show here: press ☆ on any page or app</span>';
  if (favs !== favsHtml) $('favbar').innerHTML = favsHtml = favs;
  // start page tiles
  const tiles = S.favs.slice(0, 24).map((f, i) => `<button class="tile${f.url.startsWith(W3) ? ' w3' : ''}" data-fav="${i}"><span class="ti">${favPic(f, esc((f.title || shown(f.url) || '?')[0].toUpperCase()))}</span><span class="tn">${esc(f.title || shown(f.url))}</span></button>`).join('') || '<div class="muted">No favourites yet.</div>';
  if (tiles !== tilesHtml) $('tiles').innerHTML = tilesHtml = tiles;
  // wallet button
  const wb = $('walletbtn');
  wb.classList.toggle('on', S.side === 'wallet');
  wb.classList.toggle('locked', S.wallet.exists && S.wallet.locked);
  $('walletlabel').textContent = S.wallet.tag ? '@' + S.wallet.tag : S.wallet.exists ? 'Wallet' : S.pending && S.pending.made ? 'Back up your wallet' : 'Make a wallet';
  // The user's own profile picture beside it (in the phone's round button, in place of the letter).
  myFace();
  const pic = S.wallet.tag && MYFACE.url && !$('walletface') ? MYFACE.url : ''; // (The phone draws its own.)
  let im = wb.querySelector('img.wbpic');
  if (pic && !im) { im = Object.assign(document.createElement('img'), { className: 'wbpic', alt: '' }); wb.prepend(im); }
  if (im && !pic) im.remove();
  if (im && im.getAttribute('src') !== pic) im.src = pic;
  wb.classList.toggle('haspic', !!pic);
  // mesh dot
  const m = S.mesh;
  const md = $('meshdot');
  md.className = 'icon ' + (m.state === 'linked' ? (m.local ? 'ok' : 'far') : m.state || 'connecting');
  md.title = m.state === 'linked' ? `Mesh: linked to ${arcadeName(m)}${m.node_version ? ' (Arcade ' + m.node_version + ')' : ''}${m.handle ? ' as @' + m.handle : ''}` : m.state === 'offline' ? 'Mesh: no arcade reachable — ' + noAddr(m.error || '') : 'Mesh: connecting…';
  renderSide();
  layout();
}

// ---------------------------------------------------------------- favourites & history

function toggleFav() {
  const t = cur();
  if (!t || !t.url) return;
  const i = S.favs.findIndex((f) => sameFav(f.url, t.url));
  if (i >= 0) { S.favs.splice(i, 1); toast('Removed from favourites'); }
  else { S.favs.push({ url: t.url, title: t.title || shown(t.url), icon: ownIcon(t), ...(t.pic && t.pic.of === host(t.url) ? { pic: t.pic.src } : {}), at: Date.now() }); toast('Added to favourites ★'); }
  saveFavs();
  favIcons();
  render();
}

let histT = null;
function remember(t) {
  if (t.priv || !t.url || t.url.startsWith('about:')) return;
  const last = S.history[0];
  if (last && last.url === t.url) { last.title = t.title; }
  else S.history.unshift({ url: t.url, title: t.title, at: Date.now() });
  if (S.history.length > 10000) S.history.length = 10000;
  clearTimeout(histT);
  histT = setTimeout(() => invoke('store_put', { name: 'history', value: S.history }).then(() => tellFrames('history')).catch(() => {}), 1500);
}

// ---------------------------------------------------------------- pop-ups (menu, chains)

function openPop(id, anchor, html) {
  const r = anchor.getBoundingClientRect();
  openPopAt(id, r.left, r.bottom + 6, html);
}
/** A menu at (x, y) in the window (a right-click's place); quiet: a notice, it takes no keyboard. */
function openPopAt(id, x, y, html, quiet) {
  closePop();
  const el = $(id);
  el.innerHTML = html;
  el.hidden = false;
  el.style.top = Math.max(4, Math.min(y, window.innerHeight - el.offsetHeight - 8)) + 'px';
  const w = el.offsetWidth;
  el.style.left = Math.max(8, Math.min(x, window.innerWidth - w - 8)) + 'px';
  S.pop = id;
  // The frame's copy stays (it is what gets clicked), unseen; the menu is drawn in a layer above the page.
  el.style.visibility = 'hidden';
  const b = el.getBoundingClientRect();
  const h = Math.min(b.height, window.innerHeight - b.top - 8);
  if (POPL) emitTo(POPL, 'pop-html', { html, cls: id, css: LOOK.css });
  invoke('pop_show', { x: b.left, y: b.top, w: b.width, h, gen: popGen(), quiet: !!quiet })
    .then((l) => { if (l && l !== POPL) { POPL = l; if (S.pop === id) emitTo(l, 'pop-html', { html: $(id).innerHTML, cls: id, css: LOOK.css }); } })
    .catch(() => { el.style.visibility = ''; });
}
// This window's menu layer (pop_show makes it; each window has its own).
let POPL = null;
// Each show and hide of the layer is numbered: one that arrives after a later one is dropped (they run apart).
let popN = 0;
const popGen = () => ++popN;
/** The layer made ready ahead of a menu or suggestions (never left for a key press: making it holds the window still). */
const makeLayer = () => { if (!window.PHONE) invoke('pop_make').catch(() => {}); };
/** The layer hidden, whether or not the frame thinks a menu is open (a stray one never stays up). */
const hideLayer = () => invoke('pop_hide', { gen: popGen() }).catch(() => {});
function closePop() {
  if (!S.pop) return;
  $(S.pop).hidden = true;
  $(S.pop).style.visibility = '';
  S.popWas = S.pop;
  S.popClosedAt = Date.now();
  S.pop = null;
  hideLayer();
}
listen('pop-ready', ({ payload: p }) => { if (p && p.label) POPL = p.label; if (S.pop && POPL) emitTo(POPL, 'pop-html', { html: $(S.pop).innerHTML, cls: S.pop, css: LOOK.css }); });
listen('pop-click', ({ payload: p }) => {
  if (!S.pop) return;
  const el = $(S.pop).querySelectorAll('*')[p.i];
  if (el) el.click();
});
listen('pop-close', () => (S.pop ? closePop() : hideLayer()));
document.addEventListener('mousedown', (e) => { if (S.pop && !e.target.closest('.pop') && !e.target.closest('#menubtn,#chainbtn,#addr,#startform')) closePop(); });

function menu() {
  const z = cur() && cur().zoom || 1;
  openPop('menu', $('menubtn'), `
    <button data-m="newtab">New tab <kbd>Ctrl+T</kbd></button>
    <button data-m="private">New private tab <kbd>Ctrl+Shift+N</kbd></button>
    <hr><div class="lab">File</div>
    <button data-m="open">Open file… <kbd>Ctrl+O</kbd></button>
    <button data-m="testpage" title="A page you are making, with the sandbox and wallet calls it will have once inscribed">Open as on-chain page (test)…</button>
    <button data-m="save">Save page as… <kbd>Ctrl+S</kbd></button>
    <button data-m="print">Print… <kbd>Ctrl+P</kbd></button>
    <hr><div class="lab">View</div>
    <button data-m="find">Find in page <kbd>Ctrl+F</kbd></button>
    <button data-m="zin">Zoom in (${Math.round(z * 100)}%) <kbd>Ctrl +</kbd></button>
    <button data-m="zout">Zoom out <kbd>Ctrl −</kbd></button>
    <button data-m="zreset">Actual size <kbd>Ctrl 0</kbd></button>
    <button data-m="favbar">${S.settings.favbar === false ? 'Show' : 'Hide'} favourites bar <kbd>Ctrl+Shift+B</kbd></button>
    <hr>
    <button data-m="inscribe">Inscribe…</button>
    <button data-m="history">History <kbd>Ctrl+H</kbd></button>
    <button data-m="downloads">Downloads <kbd>Ctrl+J</kbd></button>
    <button data-m="sites">Connected sites</button>
    <button data-m="saves">Saved games & sites</button>
    <button data-m="settings">Mesh & settings</button>
    <button data-m="devtools">Developer tools <kbd>F12</kbd></button>
    <hr><button data-m="welcome">Welcome &amp; help</button>
    <button data-m="about">About Arcade Browser</button>`);
}

function doMenu(m) {
  if (m.startsWith('t:')) return tabCmd(m.slice(2));
  closePop();
  const t = cur();
  switch (m) {
    case 'newtab': return newTab();
    case 'private': return newTab(null, { priv: true });
    case 'open':
      invoke('open_file').then((u) => { if (u) { const x = cur(); if (x && !x.url) go(u, x); else newTab(u, { mode: 'web2' }); } }).catch((e) => toast(String(e)));
      return;
    case 'testpage':
      invoke('open_test_page').then((u) => { if (u) { const x = cur(); if (x && !x.url) { x.mode = 'web3'; go(u, x); } else newTab(u, { mode: 'web3' }); toast(`Your page runs as it will once inscribed: sandboxed, with the wallet. ${window.PHONE ? 'Reload the tab' : 'Reload (F5)'} after you change it. Try spending on a testnet first.`, 8000); } }).catch((e) => toast(String(e)));
      return;
    case 'save': if (t && t.label) invoke('save_as', { tab: t.label, title: t.title || 'page' }).catch((e) => toast(String(e))); return;
    case 'print': return tabAct('print');
    case 'find': return openFind();
    case 'zin': return zoom(+0.1);
    case 'zout': return zoom(-0.1);
    case 'zreset': return zoom(0);
    case 'favbar': S.settings.favbar = S.settings.favbar === false; saveSettings(); return render();
    case 'jobs': return openInscribe('jobs');
    case 'devtools': return tabAct('devtools');
    case 'welcome': return openWelcome();
    case 'inscribe': return openInscribe();
    case 'about': return toast('Arcade Browser 0.1 · a light browser with the Arcade mesh and wallet built in', 6000);
    default: return openSide(m);
  }
}

function zoom(d) {
  const t = cur();
  if (!t || !t.label) return;
  t.zoom = d === 0 ? 1 : Math.min(3, Math.max(0.3, (t.zoom || 1) + d));
  invoke('tab_zoom', { tab: t.label, zoom: t.zoom }).catch(() => {});
  toast('Zoom ' + Math.round(t.zoom * 100) + '%', 1200);
}

// Receive's QR code: the address alone (what every wallet's scanner reads), made here (qrcode.js, MIT, as Arcade's own
// wallet draws it). Dark on white whatever the theme, with the 4-module quiet zone scanners need around it, as a
// vector picture. Error correction M. Kept per address: the sidebar is drawn again on every refresh.
const QR_CACHE = new Map();
function qrHtml(text, what) {
  if (!text || typeof window.qrcode !== 'function') return '';
  let url = QR_CACHE.get(text);
  if (!url) {
    try {
      const q = window.qrcode(0, 'M');
      q.addData(text);
      q.make();
      // A vector picture: sharp at any size and screen scale (no uneven modules), edges not smoothed.
      const svg = q.createSvgTag({ cellSize: 1, margin: 4, scalable: true }).replace('<svg ', '<svg shape-rendering="crispEdges" ');
      url = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(svg);
      QR_CACHE.set(text, url);
    } catch (e) {
      return '';
    }
  }
  return `<img class="qr" src="${url}" alt="QR code of your ${esc(what || '')} address" title="Scan to pay ${esc(text)}">`;
}

function chainMenu() {
  const t = cur();
  // Every chain: one the linked arcade doesn't keep is read from an arcade on the mesh that does.
  openPop('chains', $('chainbtn'), [false, true].map((test) => `<div class="lab">${test ? 'Testnets' : 'Browse chain'}</div>` + CHAINS.filter((c) => !!c.test === test).map((c) => `<button data-chain="${c.key}">${coinImg(c.key)}${esc(c.name)}${homeChain() === c.key ? ' <span class="muted">home</span>' : ''}${t && t.chain === c.key ? ' ✓' : ''}</button>`).join('')).join(''));
}

// ---------------------------------------------------------------- find

function openFind() {
  S.find = true;
  $('findbar').hidden = false;
  $('findq').focus();
  $('findq').select();
}
function find(back) {
  const t = cur();
  const q = $('findq').value;
  if (t && t.label && q) invoke('tab_find', { tab: t.label, text: q, back: !!back }).catch(() => {});
}

// ---------------------------------------------------------------- the sidebar

// (Only a page the side panel has: it never opens blank.)
const PANELS = ['wallet', 'info', 'history', 'downloads', 'sites', 'saves', 'settings', 'favs', 'passwords'];
function openSide(which) {
  if (!PANELS.includes(which)) return;
  S.side = S.side === which ? null : which;
  render();
  // (Locked: the password can be typed at once.)
  if (S.side === 'wallet') refreshWallet().then(() => { if ($('w_unlock') && S.side === 'wallet' && !(window.quickUnlock && window.quickUnlock())) $('w_unlock').focus(); });
  if (S.side === 'sites') loadGrants();
  if (S.side === 'saves') loadSaves();
  if (S.side === 'settings') { readDefault(); loadUpdate(false); loadRelay(); }
  if (S.side === 'passwords') pwOpen();
  else pwShut();
}

// How often an open wallet asks the mesh for its balances by itself.
/** How often balances (and, while locked, the profile) are checked again by themselves: Settings › Wallet. */
const CHECK_CHOICES = [1, 2, 5, 10, 30];
// The wallet locks itself after this long unused (wallet.rs lock_after); the node's wallet too.
const LOCK_CHOICES = [5, 10, 15, 30, 45, 60];
const lockAfter = () => (LOCK_CHOICES.includes(+S.settings.lock_min) ? +S.settings.lock_min : 15);
const sendLockAfter = () => invoke('wallet_lock_after', { mins: lockAfter() }).catch(() => {});
const checkEvery = () => (CHECK_CHOICES.includes(S.settings.check_min) ? S.settings.check_min : 2) * 60000;
let walletView = { tab: 'wallet', row: null, bal: {}, words: null, sendMsg: '' };
let grantsCache = {};
const freshView = () => { walletView = { tab: 'wallet', row: null, bal: {}, words: null, sendMsg: '' }; P = freshProfile(); F = freshPeople(); M = freshMail(); MPICS.clear(); mailBadge(); };

// The ARCADE chain itself opens with its genesis block on 1 January 2027; its testnet is the live ARCADE until then.
const ARC_OPENS = Date.UTC(2027, 0, 1);
const rowOf = (id) => (walletView.addrs || []).find((a) => a.id === id);
const shownRows = () => (walletView.addrs || []).filter((a) => !a.test || a.chain === 'arctest' || S.settings.testnets || a.added);
const checkable = (a) => a.chain !== 'arc' || Date.now() >= ARC_OPENS;

// The wallet opens with the last balances seen, kept on this computer, and checks them on the mesh right away.
async function refreshWallet() {
  try { S.wallet = await invoke('wallet_state'); } catch (e) {}
  let opened = false;
  if (S.wallet.exists && !S.wallet.locked && !walletView.addrs) {
    try {
      walletView.bal = await invoke('wallet_balances');
      walletView.addrs = await invoke('wallet_addresses');
      opened = true;
    } catch (e) {}
  }
  if (S.wallet.locked && walletView.addrs) freshView();
  if (S.wallet.exists && S.wallet.locked && !S.glance) { try { S.glance = await invoke('glance_get'); } catch (e) {} }
  if (!S.wallet.exists) { S.glance = null; if (!S.pending) { try { S.pending = await invoke('wallet_pending'); } catch (e) { S.pending = { made: false }; } } }
  else S.pending = null;
  render();
  if (S.wallet.exists && S.wallet.locked && S.side === 'wallet') glanceCheck();
  if (walletView.addrs && (opened || Date.now() - (walletView.checkedAt || 0) > checkEvery())) checkBalances();
  // (Both at once when the wallet opens: there by the time their tabs are.)
  if (walletView.addrs && (walletView.tab === 'profile' || (opened && S.wallet.tag))) loadProfile();
  if (walletView.addrs && (walletView.tab === 'people' || (opened && S.wallet.tag))) loadPeople();
  if (walletView.addrs && (opened || walletView.tab === 'messages')) loadMail();
}

// One address's balance, asked of the mesh: `quick`, the amount alone; else its tokens and NFTs too. What was known stays
// on screen meanwhile, and when no arcade answers.
async function loadBalance(id, quick) {
  const view = walletView, a = rowOf(id);
  if (!a || !checkable(a)) return;
  view.bal[id] = Object.assign({}, view.bal[id], { busy: true });
  if (!quick) renderSide();
  let r;
  try { r = await invoke('wallet_balance', { chain: a.chain, address: a.address, quick: !!quick }); }
  catch (e) {
    r = Object.assign({}, view.bal[id], { error: String(e) });
    delete r.busy;
  }
  if (view !== walletView) return; // locked meanwhile
  view.bal[id] = r;
  if (r.error && /wallet is locked/.test(r.error)) return refreshWallet();
  renderSide();
}

// Every address shown, a few at a time.
async function checkBalances() {
  const view = walletView;
  if (view.checking || !view.addrs) return;
  view.checking = true;
  renderSide();
  const left = shownRows().filter(checkable).map((a) => a.id);
  await Promise.all([0, 1, 2].map(async () => { while (left.length && view === walletView) await loadBalance(left.shift(), true); }));
  view.checking = false;
  view.checkedAt = Date.now();
  if (view === walletView) renderSide();
}

// While the wallet is open; Refresh checks at once.
setInterval(() => { if (S.side === 'wallet' && walletView.addrs && !document.hidden && Date.now() - (walletView.checkedAt || 0) >= checkEvery()) checkBalances(); }, 15000);

const balText = (b, unit) => !b ? '' : b.amount != null ? `${esc(b.amount)} ${esc(unit)}` : b.error ? '—' : '…';

// What a coin's address holds, by kind as in Arcade's own wallet: read when the coin is opened (holdings.js), shown under
// Send and Receive.
const holdOf = () => (walletView.holds || {})[walletView.row];
function loadHold(again) {
  const view = walletView, a = rowOf(view.row);
  if (!a || !checkable(a)) return;
  const all = (view.holds = view.holds || {}), was = all[a.id];
  if (was && !again && Date.now() - was.at < checkEvery()) return fillHold();
  const h = Object.assign(HOLDINGS.fresh(), { at: Date.now(), tab: was ? was.tab : 'nft', shown: { nft: 12, items: 12, tok: 30, dunes: 30, names: 30, maps: 30, other: 12, hist: 15 } });
  all[a.id] = h;
  const io = { x: (chain, cmd, req) => invoke('mesh_x', { chain, cmd, req }).catch((e) => { throw new Error(String(e)); }), texts: (ids) => invoke('hold_texts', { chain: a.chain, ids }), dunes: () => invoke('hold_dunes', { chain: a.chain, address: a.address }) };
  const draw = () => { if (view === walletView && view.row === a.id && all[a.id] === h) fillHold(); };
  draw();
  HOLDINGS.read(a.chain, a.address, h, io, draw).catch((e) => { h.insErr = h.insErr || e; draw(); });
}
function fillHold() {
  const box = $('w_hold'), h = holdOf();
  if (!box || !h) return;
  const html = holdHtml(rowOf(walletView.row), h);
  if (box.dataset.row === walletView.row && box.was === html) return;
  box.dataset.row = walletView.row;
  box.innerHTML = box.was = html;
  h.open ? showItem(h.open) : (stills(box), HOLDINGS.fillItems(box, h.items || [], W3));
  HOLDINGS.fillMaps(box, rowOf(walletView.row).chain, (chain, cmd, req) => invoke('mesh_x', { chain, cmd, req }));
}
// What was sent from here and isn't in a block yet: it keeps its place in the list with "Sending" over it. Kept on disk
// ("sending"), as a block can take longer than the browser is open. SENT: gone since, though an arcade may still list it.
let SENDING = [], lookingAt = 0;
const SENT = new Set();
const sendKey = (r) => `${r.chain}|${r.from}|${r.id}`;
invoke('store_get', { name: 'sending' }).then((v) => { if (Array.isArray(v)) { SENDING = v.concat(SENDING); fillHold(); } }).catch(() => {});
const saveSending = () => invoke('store_put', { name: 'sending', value: SENDING }).catch(() => {});
const sendingOf = (a, id) => SENDING.filter((r) => r.chain === a.chain && r.from === a.address && (id == null || r.id === id));
/** The list of kind `k` with what is being sent in its place, and without what has arrived elsewhere. */
function withSending(a, h, k, l) {
  if (!l || !['nft', 'names', 'maps', 'other', 'dunes'].includes(k)) return l;
  const here = (id) => ['nft', 'names', 'maps', 'other', 'dunes'].some((x) => (h[x] || []).some((i) => idOf(i) === id));
  const add = sendingOf(a).filter((r, n, all) => r.k === k && !here(r.id) && all.findIndex((x) => x.id === r.id) === n).map((r) => r.item);
  return add.concat(l.filter((i) => !SENT.has(sendKey({ chain: a.chain, from: a.address, id: idOf(i) }))));
}
const sendPill = (a, id) => { const l = sendingOf(a, id); return l.length ? `<span class="sendpill"><i></i>Sending${l[0].amount ? ' ' + esc(l.map((r) => r.amount).join(' + ')) : ''}</span>` : ''; };
/** Asks whether what is being sent is in a block. */
async function lookSending() {
  lookingAt = Date.now();
  for (const r of SENDING.slice()) {
    const t = await invoke('mesh_x', { chain: r.chain, cmd: 'explorer.tx', req: { txid: r.txid } }).catch((e) => ({ error: String(e) }));
    const done = t && t.confirmations > 0;
    // (Two days on, and nobody knows it: it was never taken into a block.)
    const lost = !done && /no transaction/.test((t && t.error) || '') && Date.now() - r.at > 1728e5;
    if (!done && !lost) continue;
    SENDING = SENDING.filter((x) => x !== r);
    if (done && !r.own && r.k !== 'dunes') SENT.add(sendKey(r));
    saveSending();
    toast(done ? `${r.name} has arrived: it’s in a block` : `${r.name} didn’t go through: it is still yours`, 7000);
    const a = walletView.row && rowOf(walletView.row);
    if (a && a.chain === r.chain && a.address === r.from) { const h = holdOf(); if (r.k === 'dunes' && !(h && h.open)) loadHold(true); else if (!(h && h.open)) fillHold(); }
  }
}
setInterval(() => { if (SENDING.length && !document.hidden && Date.now() - lookingAt >= 30000) lookSending(); }, 5000);
/** A whole number in its smallest units, written with `dec` decimals. */
function units(v, dec) {
  if (v == null) return '—';
  const s = BigInt(typeof v === 'string' ? v : Math.round(v)).toString().padStart(dec + 1, '0'), f = s.slice(s.length - dec).replace(/0+$/, '');
  return s.slice(0, s.length - dec).replace(/\B(?=(\d{3})+(?!\d))/g, ',') + (dec && f ? '.' + f : '');
}
function holdHtml(a, h) {
  if (h.open) return itemHtml(a, h);
  const c = a.chain, t20 = (ARC.of(c) || {}).t20 || 'Tokens';
  const why = (e) => esc(String((e && e.message) || e).replace(/^Error: /, ''));
  const to = (u) => `data-act="hgo" data-u="${esc(u)}"`;
  const type = HOLDINGS.type, num = insNum, show1 = (k, i) => `data-act="hopen" data-k="${k}" data-i="${esc(idOf(i))}"`;
  const line = (u, l, r, sub) => `<button class="hrow" ${u.startsWith('/') ? to(u) : u}><span class="grow">${l}${sub ? `<small>${sub}</small>` : ''}</span><span class="hr">${r}</span></button>`;
  const CATS = [
    ['nft', 'NFTs', h.nft, h.insErr, 'pictures or pages', (l) => `<div class="hgrid">${l.map((i) => `<button ${show1('nft', i)} aria-label="${esc(num(i))}">${/^image\/svg/.test(type(i)) && !(i.size > 2e6) ? `<span class="pg svg" data-still="${esc(idOf(i))}" data-type="${esc(type(i))}"><img src="${W3}/content/${esc(idOf(i))}" alt="" loading="lazy"></span>` : /^image\//.test(type(i)) || !type(i) ? `<img src="${W3}/content/${esc(idOf(i))}" alt="" loading="lazy">` : `<span class="pg"${(/^(model|video)\//.test(type(i)) && !(i.size > 12e6)) || (/^text\/html/.test(type(i)) && !(i.size > 2e6)) ? ` data-still="${esc(idOf(i))}" data-type="${esc(type(i))}"` : ''}>${KINDS[type(i).split('/')[0]] || 'Page'}</span>`}${itemStamp(h, idOf(i))}${sendPill(a, idOf(i))}<small>${esc(num(i))}</small></button>`).join('')}</div>`],
    ['items', 'Collection items', h.items, h.insErr, 'collection items', (l) => `<div class="hgrid citems">${l.map((i) => `<button ${show1('items', i)} aria-label="${esc(itemName(i))}"><span class="cpic" data-citem="${esc(idOf(i))}"><span class="cimiss">…</span></span><small>${esc(itemName(i))} ${sendPill(a, idOf(i))}<span class="cnames" data-cnames></span></small></button>`).join('')}</div>`],
    ['tok', t20, h.toks, h.tokErr || h.insErr, 'tokens', (l) => l.map((t) => line(`data-act="topen" data-i="${esc(t.tick)}"`, esc(t.shown || t.tick) + t20Pill(c, t.tick), t.overall == null ? '<small>not readable yet</small>' : esc(units(t.overall, t.dec == null ? 8 : t.dec)), t.overall != null && t.transferable != null && String(t.transferable) !== '0' ? `${esc(units(t.transferable, t.dec == null ? 8 : t.dec))} ready to transfer` : '')).join('') + (h.tokNote ? `<div class="muted">${esc(h.tokNote)}</div>` : '')],
    c === 'doge' && ['dunes', 'Dunes', h.dunes, h.duneErr, 'dunes', (l) => l.map((d) => line(show1('dunes', d), `${esc(d.spaced_name || d.name || d.id)} ${esc(d.symbol || '')} ${sendPill(a, idOf(d))}`, esc(units(d.amount, d.divisibility || 0)), esc(d.id))).join('')],
    ['names', 'Names', h.names, h.insErr, 'names', (l) => l.map((n) => line(n.id ? show1('names', n) : '/_/search/' + c + '/' + encodeURIComponent(n.name), esc(n.name) + ' ' + sendPill(a, idOf(n)), '', n.first === false ? 'claimed earlier by someone else' : '')).join('')],
    (c === 'doge' || (h.maps || []).length) && ['maps', 'Maps', h.maps, h.mapErr, 'maps', (l) => `<div class="hgrid maps">${l.map((m) => `<button ${show1('maps', m)} aria-label="${esc(m.name)}"><span class="mappic" data-mappic="${esc(m.name)}"><b>${esc(m.name.split('.')[0])}</b></span><small>${esc(m.name)} ${sendPill(a, idOf(m))}${m.first === false ? '<span class="cnames">claimed earlier by someone else</span>' : ''}</small></button>`).join('')}</div>`],
    ['other', 'Other inscriptions', h.other, h.insErr, 'other inscriptions', (l) => l.map((i) => line(show1('other', i), esc(num(i)) + ' ' + sendPill(a, idOf(i)), `<small>${esc(type(i))}</small>`, esc(String((i.content && i.content.text) || '').slice(0, 90)))).join('')],
    ['hist', 'History', h.hist, h.histErr, 'transactions', (l) => l.map((r) => { const got = BigInt(r.received || 0) - BigInt(r.sent || 0); return line(`/_/tx/${c}/${r.txid}`, got < 0n ? 'Sent' : 'Received', `<b class="${got < 0n ? '' : 'ok'}">${got < 0n ? '−' : '+'}${esc(units(String(got < 0n ? -got : got), h.dec))}</b>`, r.waiting ? 'waiting for a block' : r.time ? esc(new Date(r.time * 1000).toLocaleString([], { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' })) : r.height ? 'block ' + esc(r.height) : ''); }).join('')],
  ].filter(Boolean).filter((x) => {
    // Only what the mesh keeps of this chain (chains.js ix): ARCADE testnet has no inscriptions, so no NFTs tab and
    // no error saying to add an index (a browser can't).
    const ix = ((ARC.of(c) || {}).ix || '').split(' '), need = { nft: 'ord', items: 'ord', other: 'ord', tok: 'tokens', names: 'names', maps: 'maps', dunes: 'dunes' }[x[0]];
    return !need || ix.includes(need) || (need === 'dunes' && c === 'doge');
  });
  for (const x of CATS) { x[2] = withSending(a, h, x[0], x[2]); if (x[3] && /Chains (&|&amp;) Coins/.test(String(x[3].message || x[3]))) x[3] = null; }
  // Collection items (Matrix protocol mints) go under NFTs, above the ordinary inscriptions, each under its heading.
  {
    const ci = CATS.find((x) => x[0] === 'items'), nf = CATS.find((x) => x[0] === 'nft');
    if (ci && nf) {
    const its = ci[2] || [], drawItems = ci[5], drawNft = nf[5];
    if (nf[2]) nf[2] = its.concat(nf[2]);
    nf[5] = (l) => {
      const c = l.filter((i) => its.includes(i)), n = l.filter((i) => !its.includes(i));
      return (c.length ? `<h4 class="hsub">Matrix protocol collections</h4>${drawItems(c)}` : '') + (n.length ? `<h4 class="hsub">Inscriptions</h4>${drawNft(n)}` : '');
    };
    CATS.splice(CATS.indexOf(ci), 1);
    }
  }
  const on = CATS.find((k) => k[0] === h.tab) || CATS[0], [k, n, list, e, word, show] = on;
  const many = (k, l) => (k === 'hist' && h.txs != null ? h.txs : l.length);
  return `<div class="hcats">${CATS.map(([id, name, l, err]) => `<button data-act="hcat" data-k="${id}" class="${id === k ? 'on' : ''}">${name}${l ? ` <b>${Number(many(id, l)).toLocaleString()}</b>` : err ? '' : ' …'}</button>`).join('')}</div>
    <div class="sec">${list ? (list.length ? show(list.slice(0, h.shown[k])) + (list.length > h.shown[k] ? `<button class="btn grey full" data-act="hmore" data-k="${k}">Show more (${(list.length - h.shown[k]).toLocaleString()} left)</button>` : '') : `<div class="muted">No ${word} at this address.</div>`) : e ? `<div class="err">${why(e)}</div>` : `<div class="muted">Reading your ${esc(word)} from the mesh…</div>`}</div>`;
}

/** An HDPlay game item's stamp once opened: "Opened", and what it rolled on the line under it. */
function itemStamp(h, id, big) {
  const c = h.hdItems && h.hdItems[id];
  if (!c || !c.opened) return '';
  return `<span class="stamp${big ? ' big' : ''}">Opened${c.roll ? `<small>${esc(c.roll)}</small>` : ''}</span>`;
}
const KINDS = { model: '3D model', video: 'Video', audio: '♪ Sound', image: 'Picture' };
const idOf = (i) => String(i.id || i.txid || i.inscription_id || '');
/** A collection item's name: its number in the collection once known, else the inscription's. */
const itemName = (i) => (i.item && i.item.n != null ? `#${Number(i.item.n).toLocaleString()}` : i.itemErr ? 'A mint that didn’t count' : insNum(i));
const insNum = (i) => { const n = i.n != null ? i.n : i.number; return n != null ? '#' + Number(n).toLocaleString() : idOf(i).slice(0, 8) + '…'; };
/** One inscription, name or dune of the wallet: what it is, and Send. */
function itemHtml(a, h) {
  if (h.open.k === 'tok') return tokHtml(a, h.open.i);
  const { k, i } = h.open, dune = k === 'dunes', id = idOf(i);
  const out = sendingOf(a, id);
  const going = out.map((r) => `<div class="sec"><span class="sendpill"><i></i>Sending${r.amount ? ' ' + esc(r.amount) : ''}</span><div style="margin-top:8px">To ${r.to ? `<b>${esc(r.to)}</b> ` : ''}<span class="mono">${esc(r.address)}</span></div><div class="muted">Waiting for a block. It stays here until it has one.</div><button class="btn grey" style="margin-top:8px" data-act="hgo" data-u="/_/tx/${esc(a.chain)}/${esc(r.txid)}">See the transaction</button></div>`).join('');
  const form = going + (out.length && !dune ? '' : `<div class="sec"><h4>Send ${dune ? 'it' : k === 'names' ? 'this name' : k === 'maps' ? 'this map' : 'this inscription'}</h4>${scanned('g_to', '', '<input class="field" id="g_to" placeholder="A name, such as milk.doge, or an address" autocomplete="off" autocapitalize="off" spellcheck="false">')}<div class="swho" id="g_who"></div>
      ${dune ? '<div class="row"><input class="field" id="g_amt" placeholder="Amount" inputmode="decimal" autocomplete="off"><button class="btn grey" data-act="gall">All</button></div>' : ''}
      <div class="err" id="g_err"></div><button class="btn full" data-act="give">Review and send</button></div>`);
  if (dune) return `<div class="sh"><h2>${esc(i.spaced_name || i.name || id)} ${esc(i.symbol || '')}</h2></div><div class="bigbal">${esc(units(i.amount, i.divisibility || 0))}</div><div class="muted">Dune ${esc(id)}</div>${form}`;
  const t = HOLDINGS.type(i);
  if (k === 'items') return `<div class="sh"><h2>${esc(itemName(i))}</h2></div>
    <div class="itview citem-big" id="it_view"><span class="muted">Drawing it from its collection…</span></div><div class="cnames" id="it_names"></div>
    <div class="muted" style="margin:8px 0">Inscription ${esc(insNum(i))}${i.item ? ` · launch <span class="mono">${esc(String(i.item.launch || '').slice(0, 12))}…</span>` : ''}<div class="mono">${esc(id)}</div></div>
    <button class="btn grey" data-act="hgo" data-u="/_/inscription/${esc(id)}?chain=${esc(a.chain)}">See on Web3</button>
    ${/^[0-9a-f]{64}i\d+$/.test(id) ? form : ''}`;
  return `<div class="sh"><h2>${esc(k === 'names' || k === 'maps' ? i.name : insNum(i))}</h2></div>${(k === 'names' || k === 'maps') && i.first === false ? `<div class="err">Someone else claimed this ${k === 'maps' ? 'map' : 'name'} earlier, so it doesn’t count.</div>` : ''}
    ${k === 'maps' ? `<span class="mappic big" data-mappic="${esc(i.name)}"><b>${esc(i.name.split('.')[0])}</b></span>` : ''}${k === 'names' || k === 'maps' ? '' : `<div class="itwrap"><div class="itview" id="it_view"><span class="muted">Reading it from the mesh…</span></div>${itemStamp(h, id, true)}</div>`}
    <div class="muted" style="margin:8px 0">${[t && esc(t), i.size != null && Number(i.size).toLocaleString() + ' bytes'].filter(Boolean).join(' · ')}<div class="mono">${esc(id)}</div></div>
    <button class="btn grey" data-act="hgo" data-u="/_/inscription/${esc(id)}?chain=${esc(a.chain)}">${t === 'text/html' ? 'Open the page' : 'See on Web3'}</button>
    ${/^[0-9a-f]{64}i\d+$/.test(id) ? form : ''}`;
}
const modelJs = () => (modelJs.p = modelJs.p || new Promise((ok, no) => { const s = document.createElement('script'); s.src = 'model.js'; s.onload = ok; s.onerror = () => { modelJs.p = null; no(new Error('the 3D viewer didn’t load')); }; document.head.append(s); }));
async function itemBytes(id) {
  const r = await fetch(`${W3}/content/${id}`).catch(() => null);
  if (!r || !r.ok) throw new Error('No arcade could send it just now. Try again in a moment.');
  return { type: (r.headers.get('Content-Type') || '').split(';')[0].trim().toLowerCase(), r };
}
/** What an inscription looks like. A page is never run in here: this window holds the wallet. */
async function showItem({ k, i }) {
  const box = $('it_view');
  if (!box || k === 'dunes') return;
  if (k === 'items') {
    const d = i.item && (await HOLDINGS.itemSvg(i.item, W3).catch(() => null));
    if (!box.isConnected) return;
    box.innerHTML = d ? d.svg : `<span class="muted">${i.itemErr ? 'This mint didn’t count for its launch, so it has no item.' : 'Its collection couldn’t be read just now.'}</span>`;
    if (d && $('it_names')) $('it_names').textContent = [d.title, ...d.names].filter(Boolean).join(' · ');
    return;
  }
  const put = (tag, o) => { const el = Object.assign(document.createElement(tag), o); box.replaceChildren(el); return el; };
  // A page (or an SVG that draws other inscriptions) is never run in here: its picture, taken in a hidden tab of its own.
  const page = async () => {
    const id = idOf(i);
    if (!STILLS.has(id)) {
      put('span', { className: 'muted', textContent: 'Making a picture of this page…' });
      const pic = await invoke('nft_still', { id }).catch(() => null);
      if (pic) STILLS.set(id, pic);
    }
    if (!box.isConnected) return;
    if (STILLS.has(id)) return put('img', { src: STILLS.get(id), alt: '' });
    put('span', { className: 'muted', textContent: 'This one is a page: open it to see it (pages run in a tab of their own, never inside your wallet).' });
  };
  if (HOLDINGS.type(i) === 'text/html') return page();
  try {
    const { type, r } = await itemBytes(idOf(i));
    if (!box.isConnected) return;
    if (/html/.test(type)) return page();
    if (type.startsWith('model/')) { const b = await r.arrayBuffer(); await modelJs(); box.classList.add('tall'); return void (await MODEL.view(box, b)); }
    if (type.startsWith('image/svg')) { const t = await r.clone().text(); if (/\/content\/[0-9a-f]{64}i\d+|\/r\//i.test(t)) return page(); }
    if (/^text\/|json|javascript/.test(type)) return put('pre', { textContent: (await r.text()).slice(0, 20000) });
    const src = URL.createObjectURL(await r.blob());
    if (type.startsWith('image/')) return put('img', { src, alt: '' });
    if (/^(video|audio)\//.test(type)) return put(type.slice(0, 5), { src, controls: true, loop: true, playsInline: true });
    put('span', { className: 'muted', textContent: `A file of the kind ${type || 'unknown'}: it can’t be shown here.` });
  } catch (e) { if (box.isConnected) put('span', { className: 'err', textContent: String(e.message || e) }); }
}
// Small pictures of the 3D models and films in the list, made one after another as they come into view.
const STILLS = new Map();
// (Three at a time, the ones in view first: the hidden tabs that picture pages take a few seconds each.)
const stillWait = [];
let stillRunning = 0;
function stillNext() {
  while (stillRunning < 3 && stillWait.length) {
    const el = stillWait.shift();
    if (!el.isConnected) continue;
    stillRunning++;
    still(el).catch(() => {}).finally(() => { stillRunning--; stillNext(); });
  }
}
const stillSeen = new IntersectionObserver((es) => es.forEach((e) => {
  if (!e.isIntersecting) return;
  stillSeen.unobserve(e.target);
  stillWait.push(e.target);
  stillNext();
}), { rootMargin: '150px' });
function stills(box) { box.querySelectorAll('[data-still]').forEach((el) => (STILLS.has(el.dataset.still) ? still(el) : stillSeen.observe(el))); }
async function still(el) {
  const id = el.dataset.still, ty = el.dataset.type, film = ty.startsWith('video/'), page = /^(text\/html|image\/svg)/.test(ty);
  if (!STILLS.has(id)) {
    if (!el.isConnected) return;
    if (page) {
      // An SVG that draws no other inscription is a picture already (shown); one that does, and a page, are opened in
      // a hidden tab of their own and pictured there (never run in this window). Kept in memory only.
      if (ty.startsWith('image/svg')) {
        const { r } = await itemBytes(id);
        if (!/\/content\/[0-9a-f]{64}i\d+|\/r\//i.test(await r.text())) return;
      }
      let pic = null;
      try { pic = await invoke('nft_still', { id }); } catch (e) { pic = null; }
      if (!pic) return;
      STILLS.set(id, pic);
      if (el.isConnected) el.replaceChildren(Object.assign(document.createElement('img'), { src: pic, alt: '' }));
      return;
    }
    const { r } = await itemBytes(id);
    if (film) STILLS.set(id, URL.createObjectURL(await r.blob()) + '#t=0.1');
    else { const b = await r.arrayBuffer(); await modelJs(); STILLS.set(id, await MODEL.still(b, 240)); }
  }
  if (page) { el.replaceChildren(Object.assign(document.createElement('img'), { src: STILLS.get(id), alt: '' })); return; }
  el.replaceChildren(Object.assign(document.createElement(film ? 'video' : 'img'), film ? { src: STILLS.get(id), muted: true, preload: 'metadata' } : { src: STILLS.get(id), alt: '' }));
}

/** An error in the side panel: a long one (an arcade's raw answer) as its first part, the rest under Details. */
function errBox(e) {
  e = String(e);
  if (e.length <= 140) return `<div class="err">${esc(e)}</div>`;
  const cut = e.search(/: |\(/), head = cut > 20 && cut < 140 ? e.slice(0, cut) : e.slice(0, 120) + '…';
  return `<div class="err">${esc(head)}<details><summary>Details</summary><div class="mono">${esc(e)}</div></details></div>`;
}

/** An address box, with a Scan button beside it on the phone (android/phone-ui/scan.js reads the QR code). */
const scanned = (box, amount, html) => window.PHONE ? `<div class="scanrow">${html}<button class="btn grey" data-act="scanqr" data-for="${box}" data-amt="${amount}" title="Scan a QR code" aria-label="Scan a QR code"><svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 8V5a1 1 0 0 1 1-1h3M16 4h3a1 1 0 0 1 1 1v3M20 16v3a1 1 0 0 1-1 1h-3M8 20H5a1 1 0 0 1-1-1v-3M7 12h10"/></svg></button></div>` : html;

/** Address types (Bitcoin, Litecoin, DigiByte, Bellscoin), as Arcade V1's Wallet: the one shown, picked from a menu and
 * remembered; each type's balance below it (the chain's balance counts them all). */
const ADDR_KINDS = { got: {}, busy: {} };
async function loadKinds(chain) {
  if (ADDR_KINDS.busy[chain]) return;
  ADDR_KINDS.busy[chain] = true;
  try { ADDR_KINDS.got[chain] = await invoke('wallet_kinds', { chain }); } catch (e) { ADDR_KINDS.got[chain] = { error: String(e) }; }
  ADDR_KINDS.busy[chain] = false;
  if (S.side === 'wallet') renderSide();
}
function kindHtml(a) {
  if (!Array.isArray(a.kinds) || a.added) return '';
  const k = ADDR_KINDS.got[a.chain];
  if (!k && !ADDR_KINDS.busy[a.chain]) setTimeout(() => loadKinds(a.chain), 0);
  const bal = (id) => { const b = k && k.balances && k.balances[id]; return b ? ` · ${b.amount} ${a.unit}${b.waiting ? ` (+${b.waiting} waiting)` : ''}` : ''; };
  // (Buttons, not a drop-down: on a phone the picker closed again as the wallet redrew, and the keyboard came up.)
  return `<div class="sec"><div class="muted">Address type</div><div class="kinds">${a.kinds.map((x) => `<button class="btn ${x.id === a.kind ? '' : 'grey'}" data-act="wkind" data-kc="${esc(a.chain)}" data-k="${esc(x.id)}" aria-pressed="${x.id === a.kind}">${esc(x.label)}<small>${esc(bal(x.id).replace(/^ · /, ''))}</small></button>`).join('')}</div>
    <div class="muted">The balance above counts every type, in a block. Receive shows the type picked, and a send spends its coins with the change back to it.</div></div>`;
}
async function setKind(chain, kind) {
  try {
    const r = await invoke('wallet_set_kind', { chain, kind });
    const row = (walletView.addrs || []).find((x) => x.chain === chain && !x.added);
    const k = (r.kinds || []).find((x) => x.id === r.kind);
    if (row && k) { row.kind = r.kind; row.address = k.address; row.path = k.path; }
    toast(`${k ? k.label : kind} address shown from now on`);
  } catch (e) { toast(String(e), 6000); }
  renderSide();
}

/** One coin's Send and Receive: a button each, and what the one pressed opens. */
function payHtml(a) {
  const p = walletView.pane, w = walletView.who;
  const btn = (k, i, n) => `<button class="btn ${p === k ? '' : 'grey'}" data-act="pane" data-p="${k}" aria-expanded="${p === k}"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="${i}"/></svg>${n}</button>`;
  const open = p === 'receive' ? `<div class="sec">${qrHtml(a.address, a.name)}<div class="addrline"><div class="mono" id="w_addr">${esc(a.address)}</div><button class="icon" data-act="copy" title="Copy address" aria-label="Copy address"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V6a2 2 0 0 1 2-2h8"/></svg></button></div><div class="row" style="margin-top:8px"><button class="btn grey" data-act="explore">See on Web3</button></div><div class="muted">${esc(a.path)}</div></div>`
    : p === 'split' ? splitHtml(a)
    : p !== 'send' ? ''
    : a.can_send ? `<div class="sec">${scanned('s_to', 's_amt', '<input class="field" id="s_to" placeholder="A name, such as milk.doge, or an address" autocomplete="off" autocapitalize="off" spellcheck="false">')}<div class="swho ${w ? w.tone : ''}" id="s_who">${w ? w.html : ''}</div><input class="field" id="s_amt" placeholder="Amount (${esc(a.unit)})" inputmode="decimal" autocomplete="off">
        ${Array.isArray(a.kinds) && !a.added ? '<label class="muted"><input type="checkbox" id="s_all"> Spend from every address type (the change goes to the type shown)</label>' : ''}
        <div class="err" id="s_err">${esc(walletView.sendMsg)}</div><button class="btn full" data-act="send">Review and send</button></div>`
    : `<div class="sec"><div class="muted">${a.added ? 'This wallet\'s old kind of key is spent from Arcade.' : 'ARCADE can be sent from 1 January 2027, when its chain starts. ARCADE testnet, in your list too, can be sent now.'}</div></div>`;
  const split = a.can_send && !a.added ? btn('split', 'M12 3v7M12 10l-6 6M12 10l6 6M6 16v5M18 16v5', 'Split') : '';
  return `${kindHtml(a)}<div class="paybtns">${btn('send', 'M12 19V5M5 12l7-7 7 7', 'Send')}${btn('receive', 'M12 5v14M5 12l7 7 7-7', 'Receive')}${split}</div>${open}`;
}
// Split a coin (every chain the wallet sends on; its own Legacy address's coins): pick one of the wallet's free coins, how many to make (2 to 25), see the fee, then split.
// Several coins let a game do several things at once (buys, openings) without waiting for change to come back.
const SPLIT = { chain: null, coins: null, err: '', picks: [], n: 5, plan: null, busy: false };
function splitHtml(a) {
  if (SPLIT.chain !== a.chain) { Object.assign(SPLIT, { chain: a.chain, coins: null, err: '', picks: [], plan: null }); loadSplit(a.chain); }
  if (!SPLIT.coins) return `<div class="sec"><div class="muted">${SPLIT.err ? esc(SPLIT.err) : 'Reading your coins…'}</div></div>`;
  if (!SPLIT.coins.length) return `<div class="sec"><div class="muted">No coin can be split now. A coin must be in a block and hold no inscription or token.</div></div>`;
  const rows = SPLIT.coins.map((c) => `<label class="splitrow" style="display:flex;gap:8px;align-items:center;overflow-wrap:anywhere"><input type="checkbox" data-act="sppick" data-coin="${esc(c.coin)}" ${SPLIT.picks.includes(c.coin) ? 'checked' : ''}><span><b>${esc(c.amount)} ${esc(a.unit)}</b> <span class="muted mono">${esc(c.coin.slice(0, 10))}…:${esc(c.coin.split(':')[1])}</span></span></label>`).join('');
  const pl = SPLIT.plan;
  const total = SPLIT.coins.filter((c) => SPLIT.picks.includes(c.coin)).reduce((t, c) => t + c.value, 0);
  return `<div class="sec"><div class="muted">Tick a coin, or several to join them, and split them into smaller ones, all back to your own address, so games can do several things at once without waiting for change.${Array.isArray(a.kinds) ? ' (These are the coins of your Legacy address.)' : ''}</div>
    <div style="max-height:180px;overflow:auto;margin:8px 0">${rows}</div>
    <label class="muted" for="sp_n">Into <b id="sp_nv">${SPLIT.n}</b> coins</label>
    <input type="range" id="sp_n" min="2" max="25" step="1" value="${SPLIT.n}" style="width:100%">
    <div class="muted" id="sp_plan">${SPLIT.picks.length > 1 ? `${SPLIT.picks.length} coins ticked: ${esc(fmtKoinu(total))} ${esc(a.unit)} · ` : ''}${pl ? `${esc(pl.n)} coins of about <b>${esc(pl.each_amount)} ${esc(a.unit)}</b> each · network fee ${esc(pl.fee_amount)} ${esc(a.unit)}` : SPLIT.picks.length ? 'Working it out…' : 'Tick a coin.'}</div>
    <div class="err" id="sp_err">${esc(SPLIT.err)}</div>
    <button class="btn full" data-act="split" ${SPLIT.picks.length && pl && !SPLIT.busy ? '' : 'disabled'}>Split</button></div>`;
}
function fmtKoinu(v) { return (v / 1e8).toFixed(8).replace(/0+$/, '').replace(/\.$/, ''); }
async function loadSplit(chain) {
  try { const r = await invoke('wallet_split_coins', { chain }); if (SPLIT.chain === chain) { SPLIT.coins = r.coins; SPLIT.err = ''; } }
  catch (e) { if (SPLIT.chain === chain) SPLIT.err = String(e); }
  renderSide();
}
let SPLIT_T = 0;
async function planSplit() {
  const t = ++SPLIT_T;
  SPLIT.plan = null; SPLIT.err = '';
  if (!SPLIT.picks.length) return renderSide();
  renderSide();
  try { const r = await invoke('wallet_split', { chain: SPLIT.chain, coins: SPLIT.picks, n: SPLIT.n, go: false }); if (t === SPLIT_T) SPLIT.plan = r; }
  catch (e) { if (t === SPLIT_T) SPLIT.err = String(e); }
  if (t === SPLIT_T) renderSide();
}
// The slider: its number as it moves; the fee worked out again where it stops.
document.addEventListener('input', (e) => { if (e.target.id === 'sp_n' && $('sp_nv')) $('sp_nv').textContent = e.target.value; });
document.addEventListener('change', (e) => { if (e.target.id === 'sp_n') { SPLIT.n = Math.max(2, Math.min(25, +e.target.value || 5)); planSplit(); } });
// Who is being paid. A name is looked up while it's typed, in the index of the chain being sent on; leaving the field puts the
// address it leads to in its place, to be checked. What was found is what is paid: it isn't asked again.
const FOUND = {};
const isName = (q) => /^@.|.\../.test(q) || /^[a-z0-9][a-z0-9-]{1,23}$/i.test(q);
function whoSay(box, html, tone) {
  if (box === 's_to') { walletView.who = html ? { html, tone } : null; return renderSide(); }
  const w = $('g_who');
  if (w) { w.className = 'swho ' + (tone || ''); w.innerHTML = html; }
}
const checkIt = (r) => `<b>${esc(r.name)}</b> ${r.own ? 'is in this wallet itself' : 'is at the address above'} on ${esc(chainOf(rowOf(walletView.row).chain).name)}. ${r.note ? esc(r.note) + ' ' : ''}Check the address is right before you send:<span class="mono">${esc(r.address)}</span>`;
let whoT = null;
document.addEventListener('input', (e) => {
  const box = e.target.id;
  if (box !== 's_to' && box !== 'g_to') return;
  const view = walletView, a = rowOf(view.row), q = e.target.value.trim();
  const mine = () => view === walletView && view.row === a.id && $(box) && $(box).value.trim() === q;
  clearTimeout(whoT);
  FOUND[box] = null;
  view.sendMsg = '';
  if (!isName(q)) return whoSay(box, '');
  whoSay(box, 'Looking it up on the mesh…');
  whoT = setTimeout(async () => {
    try {
      const r = await invoke('wallet_resolve', { chain: a.chain, to: q });
      if (!mine()) return;
      r.q = q;
      FOUND[box] = r;
      if (r.options) return whoPick(box, r);
      whoSay(box, `✓ <b>${esc(r.name || '')}</b> ${r.own ? '(this wallet itself) ' : ''}<span class="mono">${esc(r.address)}</span>`, 'good');
      if (document.activeElement !== $(box)) fillWho(box);
    } catch (x) { if (mine()) whoSay(box, esc(String(x)), 'bad'); }
  }, 600);
});
/** More than one wallet has such a name: which one? */
function whoPick(box, r) {
  whoSay(box, `More than one wallet has that name on ${esc(chainOf(rowOf(walletView.row).chain).name)}. Pick one:${r.options.map((o, i) => `<button class="whopick" data-act="whopick" data-b="${box}" data-n="${i}"><b>${esc(o.name)}</b>${o.own ? ' (this wallet itself)' : ''}<span class="mono">${esc(o.address)}</span></button>`).join('')}`);
}
function fillWho(box) {
  const r = FOUND[box], f = $(box);
  if (!r || !r.name || !f || f.value === r.address) return;
  f.value = r.address;
  whoSay(box, '⚠ ' + checkIt(r), 'note');
}
document.addEventListener('focusout', (e) => { if (e.target.id === 's_to' || e.target.id === 'g_to') setTimeout(() => fillWho(e.target.id), 0); });
/** The address to pay for what is in field `box`: {address, name}, and the words for the sheet. */
async function payee(box, a) {
  const typed = $(box).value.trim(), was = FOUND[box];
  const r = was && was.address && (was.address === typed || was.q === typed) ? was : was && was.options && was.q === typed ? was : await invoke('wallet_resolve', { chain: a.chain, to: typed });
  if (r.options) { r.q = typed; FOUND[box] = r; whoPick(box, r); throw new Error('More than one wallet has that name: pick one above.'); }
  if (r.name) { FOUND[box] = r; fillWho(box); }
  r.text = r.name ? `To ${r.name}${r.own ? ' (this wallet itself)' : ''}\nAddress: ${r.address}\n\n⚠ ${r.note ? r.note + ' ' : ''}Make sure this is the right wallet before you send.` : `To ${r.address}`;
  return r;
}
/** Sends the inscription, name or dunes that is open. */
// ---------------------------------------------------------------- tokens sent in one step (t20send.rs)

/** Chains whose tokens this browser sends in one step (a Doginals transfer note, then its forward). */
const T20_ONE = ['doge', 'dogetest', 'pep', 'peptest', 'dgb', 'dgbtest', 'wjk', 'shic'];
let T20 = [];
const free20 = (t) => { try { return (BigInt(t.overall || 0) - BigInt(t.transferable || 0)).toString(); } catch (e) { return '0'; } };
async function loadT20() { try { T20 = await invoke('t20_list'); } catch (e) { T20 = []; } }
const t20Of = (c, tick) => T20.filter((j) => j.chain === c && String(j.tick).toLowerCase() === String(tick).toLowerCase() && (j.step === 'note' || j.step === 'sent'));
const t20Pill = (c, tick) => (t20Of(c, tick).length ? ' <span class="sendpill"><i></i>Sending</span>' : '');
const T20_STEP = { note: 'Making the transfer note', sent: 'Sent, waiting for a block', done: 'Sent', failed: 'Not sent' };
setInterval(() => { if (T20.some((j) => j.step === 'note' || j.step === 'sent') && !document.hidden) loadT20().then(() => { const h = holdOf(); if (h && h.open && h.open.k === 'tok') renderSide(); }); }, 15000);
loadT20();

/** A token of the wallet: how much, Send in one step, and its sends under way. */
function tokHtml(a, t) {
  const dec = t.dec == null ? 8 : t.dec, name = t.shown || t.tick, c = a.chain;
  const going = T20.filter((j) => j.chain === c && String(j.tick).toLowerCase() === String(t.tick).toLowerCase()).slice(0, 5).map((j) => `<div class="sec">${j.step === 'note' || j.step === 'sent' ? '<span class="sendpill"><i></i>Sending</span>' : `<b>${esc(T20_STEP[j.step] || j.step)}</b>`} <b>${esc(j.amount)} ${esc(name)}</b>
      <div style="margin-top:6px">To <span class="mono">${esc(j.to)}</span></div><div class="muted">${esc(T20_STEP[j.step] || '')}${j.last ? ' · ' + esc(j.last) : ''}</div></div>`).join('');
  const form = T20_ONE.includes(c) ? `<div class="sec"><h4>Send ${esc(name)}</h4>${scanned('g_to', '', '<input class="field" id="g_to" placeholder="A name, such as milk.doge, or an address" autocomplete="off" autocapitalize="off" spellcheck="false">')}
      <div class="row"><input class="field" id="g_amt" placeholder="Amount" inputmode="decimal" autocomplete="off"><button class="btn grey" data-act="tall">All</button></div>
      <div class="muted">One step for you: a transfer note is inscribed to your own address, and once a block has it and the token index counts it, the note goes to them by itself. Keep the browser open until then.</div>
      <div class="err" id="g_err"></div><button class="btn full" data-act="tsend">Review and send</button></div>` : `<div class="sec muted">Tokens on this chain can't be sent from here yet.</div>`;
  return `<div class="sh"><h2>${esc(name)}</h2></div><div class="bigbal">${esc(units(t.overall, dec))}</div>
    <div class="muted">${esc(units(free20(t), dec))} free to send${String(t.transferable || '0') !== '0' ? ` · ${esc(units(t.transferable, dec))} in transfer notes already (send those from Other inscriptions)` : ''}</div>
    <button class="btn grey" data-act="tpage" data-u="/_/token/${esc(c)}/${encodeURIComponent(t.tick)}" style="margin-top:8px">Token page</button>${going}${form}`;
}

async function sendTokens() {
  const view = walletView, a = rowOf(view.row), h = holdOf(), t = h.open.i, name = t.shown || t.tick;
  const say = (x) => { const e = $('g_err'); if (e) e.textContent = x; }, busy = (on) => { const b = document.querySelector('[data-act="tsend"]'); if (b) b.disabled = on; };
  if (!$('g_to').value.trim()) return say('Fill in who it goes to.');
  const amount = $('g_amt').value.trim().replace(/,/g, '');
  if (!(+amount > 0)) return say('Type how much to send.');
  busy(true);
  say('Getting it ready…');
  try {
    const who = await payee('g_to', a);
    const s = await invoke('t20_review', { chain: a.chain, from: a.address, tick: t.tick, amount, to: who.address });
    say('');
    if (view !== walletView || view.row !== a.id) return;
    if (!(await ask(`Send ${s.amount} ${name}?`, `${who.text}\n\nTwo transactions, one yes:\n1. A transfer note for ${s.amount} ${name} to your own address: network fee ${s.note_fee} ${s.unit}, plus ${s.postage} ${s.unit} that rides on the note and goes to them with it.\n2. Once a block has the note and the token index counts it (often a few minutes), the note goes to them: network fee about ${s.forward_fee} ${s.unit}.\n\nAbout ${s.total} ${s.unit} in all. Keep the browser open, and unlocked, until it is sent. This can't be undone.`, 'Send'))) return;
    await invoke('t20_go');
    await loadT20();
    renderSide();
    toast(`Sending ${s.amount} ${name}: the transfer note goes first, then the tokens go to them by themselves.`, 8000);
  } catch (e) { say(String((e && e.message) || e)); } finally { busy(false); }
}

async function giveItem(btn) {
  const view = walletView, a = rowOf(view.row), h = holdOf(), { k, i } = h.open, dune = k === 'dunes', id = idOf(i);
  const say = (t) => { const e = $('g_err'); if (e) e.textContent = t; }, busy = (on) => { const b = document.querySelector('[data-act="give"]'); if (b) b.disabled = on; };
  if (!$('g_to').value.trim()) return say('Fill in who it goes to.');
  const amount = dune ? $('g_amt').value.trim().replace(/,/g, '') : null;
  if (dune && !(+amount > 0)) return say('Type how much to send.');
  busy(true);
  say('Getting it ready…');
  try {
    const who = await payee('g_to', a);
    const q = { chain: a.chain, from: a.address, to: who.address, what: dune ? 'dunes' : 'inscription', id, amount };
    let s;
    try { s = await invoke('wallet_give', { ask: q }); } catch (e) {
      if (!/also holds dunes/.test(String(e))) throw e;
      say('');
      if (!(await ask('Send the dunes with it?', `${e}.`, 'Send both'))) return;
      s = await invoke('wallet_give', { ask: Object.assign(q, { both: true }) });
    }
    say('');
    if (view !== walletView || view.row !== a.id) return;
    if (!(await ask(`Send ${k === 'names' || k === 'maps' ? i.name : s.what}?`, `${who.text}\n\nNetwork fee: ${s.fee} ${s.unit}${s.notes.length ? '\n\n' + s.notes.join('\n') : ''}\n\nThis can't be undone.`, 'Send'))) return;
    const r = await invoke('wallet_give_send', { txid: s.txid });
    h.open = null;
    const { name, n, number, ct, content_type, type, size, spaced_name, symbol, divisibility } = i;
    SENDING.push({ chain: a.chain, from: a.address, k, id, txid: r.txid, at: Date.now(), to: who.name || '', address: who.address, own: who.address === a.address, amount: dune ? amount : '',
      name: dune ? `${amount} ${spaced_name || name || 'of the dune'}` : k === 'names' || k === 'maps' ? name : `Inscription ${insNum(i)}`,
      item: Object.assign({ id, name, n, number, ct, content_type, type, size, spaced_name, symbol, divisibility }, dune ? { amount: i.amount } : {}) });
    saveSending();
    lookingAt = Date.now();
    renderSide();
    toast(`Sending · ${String(r.txid).slice(0, 12)}… It stays in your list until it is in a block.`, 7000);
    loadBalance(a.id);
  } catch (e) { say(String((e && e.message) || e)); } finally { busy(false); }
}

/** The top of the wallet panel: its three pages, and Lock. */
function walletHead(locked) {
  const t = (k, n) => `<button data-act="v${k}" class="${walletView.tab === k ? 'on' : ''}">${n}</button>`;
  return `<div class="sh"><div class="vtabs">${t('wallet', 'Wallet')}${t('profile', 'Profile')}${t('people', 'Followers')}${t('messages', `Messages${unreadAll() ? ` <b class="mn">${unreadAll()}</b>` : ''}`)}</div>${locked ? '<span class="padlock on" title="The wallet is locked" aria-label="Locked"><svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg></span>' : '<button class="padlock" data-act="lock" title="Lock the wallet" aria-label="Lock the wallet"><svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg></button>'}</div>`;
}

/** After the first start: what is left to do (first ARCADE, the @name, then the profile), until done or put away. */
function startedHtml() {
  if (!S.settings.firstrun) return '';
  const name = !!S.wallet.tag, prof = !!S.settings.profiled, coins = name || hasArcade();
  if (name && prof) { S.settings.firstrun = false; saveSettings(); return ''; }
  const st = (done, n, t, more) => `<li class="${done ? 'done' : ''}"><b>${done ? '✓' : n}</b><span>${t}${done ? '' : more || ''}</span></li>`;
  return `<div class="sec started"><h4>Getting started</h4><ol>
    ${st(true, 1, 'Your wallet is saved and backed up')}
    ${st(coins, 2, 'Your first ARCADE', ': on its way, free, once (asked for when you saved your wallet).')}
    ${st(name, 3, 'Claim your @name', ': below. It opens Web3 and costs a fraction of an ARCADE.')}
    ${st(prof, 4, 'Make your profile', ` <button class="btn grey" data-act="vprofile" ${name ? '' : 'disabled title="After your @name"'}>Open Profile</button>`)}
  </ol><span class="back" data-act="startedoff">Hide this</span></div>`;
}

// ---------------------------------------------------------------- first ARCADE: the browser faucet (faucet.rs)
// Once the wallet is saved (and before the @name) the browser asks by itself, no button: firstAuto. It asks the linked arcade (Arcade V1's browser
// faucet). Any arcade with welcomes on sends 1 ARCADE, once per address. The screen asks again every few seconds and
// shows each step until it arrives, then points to the @name and the profile.
const FIRST = { state: '', msg: '', txid: '', since: 0, timer: 0 };
const FIRST_EVERY = 5000, FIRST_GIVE_UP = 20 * 60 * 1000;
/** Whether this wallet's ARCADE address holds any ARCADE (as the wallet last read it). */
function hasArcade() {
  const b = walletView.bal && walletView.bal.arctest;
  return FIRST.state === 'arrived' || !!(b && b.amount != null && parseFloat(b.amount) > 0);
}
/** The first ARCADE, asked for by itself: when a wallet is saved, and (once a run) when one without ARCADE or an
 *  @name is opened. */
function firstAuto(saved) {
  if (S.wallet.tag || S.mesh.handle || hasArcade() || (FIRST.state && FIRST.state !== 'error' && !saved)) return;
  if (!saved && firstAuto.tried) return;
  firstAuto.tried = true;
  FIRST.state = 'asked'; FIRST.msg = ''; FIRST.txid = ''; FIRST.since = Date.now();
  toast('Your first ARCADE is on its way. Once it’s here, register your @name to get into the Web3 browser.', 9000);
  renderSide();
  firstAsk();
}
async function firstAsk() {
  clearTimeout(FIRST.timer);
  let r;
  try { r = await invoke('wallet_first_arcade'); }
  catch (e) { FIRST.state = 'error'; FIRST.msg = String(e); renderSide(); return; }
  const was = FIRST.state;
  FIRST.state = r.state; FIRST.txid = r.txid || FIRST.txid; FIRST.msg = r.why || '';
  if (r.state === 'arrived') {
    if (was !== 'arrived') { toast('Your first ARCADE arrived: now claim your @name'); loadBalance('arctest', true); }
  } else if (r.state === 'used') {
    loadBalance('arctest', true);
  } else if (Date.now() - FIRST.since < FIRST_GIVE_UP) {
    FIRST.timer = setTimeout(firstAsk, FIRST_EVERY);
  } else {
    FIRST.state = 'error'; FIRST.msg = 'No arcade has sent it yet. Try again later: arcades send it once their welcomes are on and they have ARCADE to spare.';
  }
  renderSide();
}
/** The first-ARCADE part of the @name section: the button, then the steps as they happen. */
function firstHtml(arc) {
  if (!arc || S.wallet.tag || S.mesh.handle) return '';
  const s = FIRST.state;
  if (!s) { if (!hasArcade()) setTimeout(() => firstAuto(false), 0); return ''; }
  if (s === 'used') return `<div class="first"><div class="muted">${esc(FIRST.msg || 'This ARCADE address has had ARCADE before, so it gets no first ARCADE.')} Send a little ARCADE to your ARCADE address below instead.</div></div>`;
  if (s === 'error') return `<div class="first"><div class="err">${esc(FIRST.msg)}</div><button class="btn grey" data-act="firstarc">Try again</button></div>`;
  const step = (done, now, t) => `<li class="${done ? 'done' : now ? 'now' : ''}"><b>${done ? '✓' : now ? '…' : '·'}</b><span>${t}</span></li>`;
  const sent = s === 'sending' || s === 'arrived', came = s === 'arrived';
  const waited = Math.floor((Date.now() - FIRST.since) / 60000);
  return `<div class="first"><h5>Your first ARCADE</h5><ol class="steps">
      ${step(true, false, 'Asked the arcades on the mesh')}
      ${step(sent, !sent, sent ? `An arcade sent it${FIRST.txid ? ` <span class="mono">${esc(FIRST.txid.slice(0, 12))}…</span>` : ''}` : `Waiting for an arcade to send it${waited >= 2 ? ` (${waited} min: still asking)` : ''}`)}
      ${step(came, sent && !came, came ? '1 ARCADE arrived' : 'Arriving in your wallet')}
    </ol>${came ? '<div class="ok">Now claim your @name below, then make your profile: they open the decentralised Web3 side of Arcade.</div>' : ''}</div>`;
}

/** How fresh the balances are, and Refresh. */
function checkedHtml() {
  const bad = shownRows().filter((a) => walletView.bal[a.id] && walletView.bal[a.id].error).map((a) => a.name);
  const at = walletView.checkedAt && new Date(walletView.checkedAt).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const t = walletView.checking ? 'Checking your balances on the mesh…' : bad.length ? `Couldn't check ${bad.slice(0, 3).join(', ')}${bad.length > 3 ? ` and ${bad.length - 3} more` : ''}: last known shown` : at ? `Checked on the mesh at ${at}` : 'Last known balances';
  return `<div class="checked"><span class="muted">${esc(t)}</span><button class="btn grey" data-act="refresh" ${walletView.checking ? 'disabled' : ''} title="Check your balances on the mesh now">↻ Refresh</button></div>`;
}

// ---------------------------------------------------------------- the wallet while locked: what it showed last (glance)

/** What the open wallet shows, kept on this device (lib.rs glance_keep) for when it is locked. */
let glanceWas = '', glanceT = 0;
function keepGlance() {
  if (!S.wallet.exists || S.wallet.locked || !walletView.addrs) return;
  clearTimeout(glanceT);
  glanceT = setTimeout(() => {
    if (S.wallet.locked || !walletView.addrs) return;
    const old = S.glance || {}, bal = {};
    for (const a of walletView.addrs) { const b = walletView.bal[a.id]; if (b && b.amount != null) bal[a.id] = { amount: b.amount, waiting: b.waiting || null, sure: !!b.sure, at: b.at || Math.floor(Date.now() / 1000) }; }
    const card = P.st && P.st.card ? P.st.card : old.card || null;
    const v = { tag: S.wallet.tag || null, rows: walletView.addrs.map((a) => ({ id: a.id, chain: a.chain, name: a.name, label: a.label || '', unit: a.unit, address: a.address, test: !!a.test, added: !!a.added })),
      bal, card: card ? { profile: card.profile || null, tag: card.tag || null } : null, pic: MYFACE.url || (MYFACE.tag === old.tag ? old.pic : '') || '', pic_id: MYFACE.id || old.pic_id || null,
      unread: typeof unreadAll === 'function' ? unreadAll() : old.unread || 0, checked: walletView.checkedAt || old.checked || 0, card_at: old.card_at || 0 };
    const j = JSON.stringify(v);
    if (j === glanceWas) return;
    glanceWas = j;
    S.glance = v;
    invoke('glance_keep', { v }).catch(() => {});
  }, 1500);
}

/** While locked: the balances, then the profile, read again by address when older than the setting (or `now`). */
async function glanceCheck(now, only) {
  const g = S.glance;
  if (!g || !g.rows || glanceCheck.busy) return;
  if (!now && Date.now() - (g.checked || 0) < checkEvery()) return;
  glanceCheck.busy = true;
  const rows = g.rows.filter((r) => (only ? r.id === only : (!r.test || r.chain === 'arctest' || S.settings.testnets || r.added)) && (r.chain !== 'arc' || Date.now() >= ARC_OPENS));
  g.busy = new Set(rows.map((r) => r.id));
  renderSide();
  const left = rows.slice();
  await Promise.all([0, 1, 2].map(async () => {
    while (left.length) {
      const r = left.shift();
      try { g.bal = g.bal || {}; g.bal[r.id] = await invoke('glance_balance', { id: r.id, chain: r.chain, address: r.address }); delete (g.err || {})[r.id]; }
      catch (e) { (g.err = g.err || {})[r.id] = String(e); }
      g.busy.delete(r.id);
      if (S.glance === g) renderSide();
    }
  }));
  if (!only) {
    g.checked = Date.now();
    try { const n = await invoke('glance_profile'); if (S.glance === g && n) { Object.assign(g, { card: n.card, pic: n.pic, pic_id: n.pic_id, card_at: n.card_at }); if (n.pic) { MYFACE.url = n.pic; render(); } } } catch (e) { /* the kept card stays */ }
  }
  glanceCheck.busy = false;
  if (S.glance === g) renderSide();
}
setInterval(() => { if (S.wallet.exists && S.wallet.locked && S.side === 'wallet' && !document.hidden) glanceCheck(); }, 15000);

/** The locked wallet's top: who it is and what it holds, as last seen, with Refresh; Unlock below. */
function glanceHtml() {
  const g = S.glance;
  if (!g || !g.rows) return '';
  const prof = (g.card && g.card.profile) || {}, at = g.checked && new Date(g.checked).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const pic = g.pic ? `<img class="gpic" src="${esc(g.pic)}" alt="">` : `<span class="gpic">${esc(((g.tag || prof.n || '?')[0] || '?').toUpperCase())}</span>`;
  const rows = g.rows.filter((r) => (!r.test || r.chain === 'arctest' || S.settings.testnets || r.added));
  const busy = g.busy && g.busy.size;
  const row = (r) => { const b = (g.bal || {})[r.id], bad = (g.err || {})[r.id], open = r.chain !== 'arc' || Date.now() >= ARC_OPENS; return `<div class="chainrow glrow">${open ? `<button class="rowref${g.busy && g.busy.has(r.id) ? ' spin' : ''}" data-act="glref" data-row="${esc(r.id)}" title="Check this balance now" aria-label="Check ${esc(r.label || r.name)} now">↻</button>` : ''}${coinImg(r.chain)}<span class="nm">${esc(r.label || r.name)}<small class="mono">${esc(r.address.slice(0, 10))}…${esc(r.address.slice(-6))}</small></span><span class="bal ${bad ? 'old' : ''}" ${bad ? `title="${esc(bad)}"` : ''}>${!open ? '<small>from Jan 2027</small>' : b ? `${esc(b.amount)} ${esc(r.unit)}` : '…'}${b && b.waiting ? `<small>+${esc(b.waiting)} waiting</small>` : ''}</span></div>`; };
  return `<div class="glance"><div class="ghead">${pic}<div><b>${g.tag ? '@' + esc(g.tag) : 'Your wallet'}</b>${prof.n ? `<div>${esc(prof.n)}</div>` : ''}${g.unread ? `<div class="muted">${g.unread} unread message${g.unread === 1 ? '' : 's'}: unlock to read</div>` : ''}</div></div>
    <div class="checked"><span class="muted">${busy ? 'Checking on the mesh…' : at ? `Checked on the mesh at ${esc(at)}` : 'As last seen'}</span><button class="btn grey" data-act="glrefall" ${busy ? 'disabled' : ''} title="Check every balance now">↻ Refresh all</button></div>
    <div class="sec">${rows.map(row).join('')}</div><div class="muted">Unlock to send, see what each holds, or change your profile.</div></div>`;
}

// ---------------------------------------------------------------- the public profile (Arcade's People → My profile)

const freshProfile = () => ({ st: null, err: '', form: { name: '', about: '', link: '' }, keep: null, pic: null, dirty: false, msg: '', tone: '', busy: false, add: null });
let P = freshProfile();
const FACES = new Map(); // a picture's blob id -> its data: address, while the browser runs
const arcs = (v) => (v / 1e8).toLocaleString(undefined, { maximumFractionDigits: v < 1e6 ? 5 : 3 });

// What was published and isn't in a block yet.
const waiting = (st) => !!st && (!!st.sent || st.rows.some((r) => r.state === 'waiting'));

async function loadProfile() {
  const p = P;
  if (p.loading) return;
  p.loading = true;
  // What was last known shows at once; the mesh is asked meanwhile.
  if (!p.st) invoke('profile_state', { kept: true }).then((st) => { if (p === P && !p.st) { useProfile(p, st); renderSide(); } }).catch(() => {});
  try {
    const st = await invoke('profile_state');
    if (p !== P) return;
    p.err = '';
    useProfile(p, st);
  } catch (e) { if (p === P) p.err = String(e); }
  finally { p.loading = false; }
  renderSide();
}
function useProfile(p, st) {
    p.st = st;
    myFaceOf(st);
    // (For the welcome guide's steps: a profile is on the chain.)
    const there = !!(st.card && st.card.profile);
    if (!!S.settings.profiled !== there) { S.settings.profiled = there; saveSettings(); }
    const v = st.sent || (st.card && st.card.profile) || {};
    if (!waiting(st) && p.tone === 'good') p.msg = '';
    if (!p.dirty) {
      p.form = { name: v.n || '', about: v.b || '', link: v.u || '' };
      p.keep = v.p || null;
    }
    if (p.keep && !FACES.has(p.keep)) {
      FACES.set(p.keep, '');
      const id = p.keep;
      invoke('profile_picture', { id }).then((u) => { FACES.set(id, u); renderSide(); }).catch(() => setTimeout(() => FACES.delete(id), 60000));
    }
}
const keptNote = (st, err) => !st.kept ? '' : `<div class="muted" style="margin-top:8px">${err ? `Last known. The mesh didn’t answer: ${esc(err)}` : 'Last known: checking the mesh…'}</div>`;
// Until what was just published is in a block (and while a claim is).
setInterval(() => {
  if (S.side === 'wallet' && walletView.addrs && walletView.tab === 'profile' && !document.hidden && !P.busy && (waiting(P.st) || (P.err && (!P.st || P.st.kept)))) loadProfile();
}, 20000);

const formText = () => {
  const o = {};
  for (const [k, t] of [['b', P.form.about], ['n', P.form.name], ['p', P.pic ? '0'.repeat(64) : P.keep], ['u', P.form.link]]) if (t && t.trim()) o[k] = t.trim();
  return JSON.stringify(o);
};
/** What Publish would send: {what: [...], cost} (about: the arcade's rate is asked again when it's built). */
function toPublish() {
  const st = P.st, v = st.sent || (st.card && !st.card.from_home && st.card.profile) || {};
  const fee = (bytes) => Math.ceil((bytes + 220) * st.fee_per_kb / 1000);
  const what = [];
  let cost = 0;
  if (P.pic) { what.push('your picture'); cost += Math.ceil(P.pic.size / 1000) * st.picture_kb + fee(60); }
  const now = formText();
  if (P.pic || now !== JSON.stringify(Object.fromEntries(['b', 'n', 'p', 'u'].filter((k) => v[k]).map((k) => [k, v[k]])))) {
    what.push('your profile');
    cost += fee(new TextEncoder().encode(now).length);
  }
  const off = st.rows.filter((r) => r.state === 'removed' && r.on_chain).length;
  const n = st.rows.filter((r) => r.state === 'new' || (off && r.state === 'verified')).length;
  if (n || off) {
    what.push(off ? 'your new list of addresses' : `${n} address${n === 1 ? '' : 'es'}`);
    for (let i = n; i > 0 || (i === n && off); i -= 7) cost += fee(Math.max(0, Math.min(7, i)) * 108 + 20);
  }
  return { what, cost };
}
const costText = () => {
  const t = toPublish();
  if (!t.what.length) return waiting(P.st) ? 'Waiting for the next block.' : 'Your card is up to date.';
  const short = P.st.have != null && P.st.have < t.cost + 100000;
  return `Publishes ${t.what.join(' and ').replace(/ and (?=.* and )/, ', ')} on the ARCADE chain for about ${arcs(t.cost)} ARCADE.${short ? ` Your ARCADE address has ${arcs(P.st.have)}: send it a little more first.` : ''}`;
};

// The user's own profile picture (its blob id from the card on the chain, or one just sent), for the wallet button.
// Read once a tag is known (and again when the profile is read in the wallet), kept in memory only.
const MYFACE = { tag: null, id: null, url: '', asked: false };
function myFace() {
  if (MYFACE.tag !== (S.wallet.tag || null)) Object.assign(MYFACE, { tag: S.wallet.tag || null, id: null, url: '', asked: false });
  // (While locked, or until the mesh answers: the picture kept from the last time the wallet was open.)
  if (!MYFACE.url && S.glance && S.glance.pic && S.glance.tag === MYFACE.tag) MYFACE.url = S.glance.pic;
  if (!MYFACE.tag || MYFACE.asked || !S.wallet.exists) return;
  MYFACE.asked = true;
  invoke('profile_state', { kept: true }).then(myFaceOf).catch(() => {});
  invoke('profile_state').then(myFaceOf).catch(() => { setTimeout(() => (MYFACE.asked = false), 120000); });
}
async function myFaceOf(st) {
  const v = (st && (st.sent || (st.card && st.card.profile))) || {};
  const id = v.p || null;
  if (!id) { if (st && st.card && MYFACE.id) { MYFACE.id = null; MYFACE.url = ''; render(); } return; }
  if (id === MYFACE.id && MYFACE.url) return;
  MYFACE.id = id;
  const u = FACES.get(id) || (await invoke('profile_picture', { id }).catch(() => ''));
  if (MYFACE.id !== id || !u) return;
  FACES.set(id, u);
  MYFACE.url = u;
  render();
}

function avatarHtml(big) {
  const u = P.pic ? P.pic.url : P.keep && FACES.get(P.keep);
  const l = (P.form.name || S.wallet.tag || '?').replace(/^@/, '').slice(0, 1).toUpperCase();
  return u ? `<img class="av${big ? ' big' : ''}" src="${esc(u)}" alt="">` : `<span class="av${big ? ' big' : ''}">${esc(l)}</span>`;
}

const SEGWIT = ['ltc', 'btc', 'dgb', 'ltctest', 'btctest', 'dgbtest'];
function addHtml() {
  const d = P.add;
  if (!d) return '<button class="btn grey full" data-act="addopen">Add another wallet</button>';
  if (d.choose) {
    return `<div class="muted">Those words give two addresses, depending on the app that made them. Which one is yours?</div>
      ${d.choose.map((c) => `<button class="btn grey full pickaddr" data-act="addpick" data-pick="${esc(c.address)}"><span class="mono">${esc(c.address)}</span><span class="muted">${c.amount == null ? 'balance not known' : esc(c.amount) + ' ' + esc(d.unit)}</span></button>`).join('')}
      <span class="back" data-act="addclose">Cancel</span>`;
  }
  const cs = CHAINS.filter((c) => !/^arc/.test(c.key) && (!c.test || S.settings.testnets) && (walletView.addrs || []).some((a) => a.chain === c.key));
  return `<select class="field" id="a_chain">${cs.map((c) => `<option value="${c.key}">${esc(c.name)}</option>`).join('')}</select>
    <input class="field" id="a_name" maxlength="60" placeholder="A name for it, e.g. Savings" autocomplete="off">
    <input class="field" id="a_secret" type="password" placeholder="Its private key, or its 12 or 24 words" autocomplete="off" spellcheck="false">
    <select class="field" id="a_kind"><option value="legacy">Ordinary address</option><option value="p2sh-p2wpkh">SegWit address (3…, M…, S…): Litecoin, Bitcoin, DigiByte</option><option value="p2wpkh">Native SegWit (ltc1…, bc1…, dgb1…)</option></select>
    <div class="muted">The key stays on this computer, encrypted. It is never published: your card only gets a signature proving the address is yours.</div>
    <div class="err" id="a_err">${esc(d.err || '')}</div>
    <div class="row"><button class="btn grey" data-act="addclose">Cancel</button><button class="btn grow" data-act="addgo">${d.busy ? 'Looking it up…' : 'Add this wallet'}</button></div>`;
}

function profileHtml() {
  const head = walletHead(false);
  if (!P.st) {
    if (!S.wallet.tag && !S.mesh.handle) return `${head}<div class="sec"><h4>Your public profile</h4><div class="muted">Your name, picture and addresses, for everyone on Arcade. It belongs to your @name: claim one first.</div><button class="btn full" style="margin-top:10px" data-act="vwallet">Get your @name</button></div>`;
    return `${head}<div class="sec">${P.err ? `<div class="err">${esc(P.err)}</div><button class="btn grey" data-act="profload">Try again</button>` : '<div class="muted">Reading your profile from the ARCADE chain…</div>'}</div>`;
  }
  const c = P.st.card || {}, f = P.form, rows = P.st.rows;
  const tag = c.tag || S.mesh.handle || S.wallet.tag;
  const on = rows.filter((r) => r.state === 'verified').length;
  const t = toPublish();
  const short = P.st.have != null && P.st.have < t.cost + 100000;
  const said = { verified: '<span class="ok">✓ verified</span>', waiting: '<span class="muted">waiting for a block</span>', new: '<span class="muted">not published yet</span>', removed: '<span class="muted">not on your card</span>' };
  const link = f.link.trim();
  return `${head}${keptNote(P.st, P.err)}
    <div class="sec pcard">
      <div class="row">${avatarHtml(true)}<div class="grow"><div class="pname" id="p_cname">${esc(f.name || (tag ? '@' + tag : 'No name yet'))}</div>${tag ? `<div class="gold">@${esc(tag)}</div>` : ''}<div class="muted"><a data-act="vpeople" data-v="followers">${+c.followers || 0} follower${+c.followers === 1 ? '' : 's'}</a> · <a data-act="vpeople" data-v="following">${+c.following || 0} following</a></div></div></div>
      ${f.about.trim() ? `<div class="pabout">${esc(f.about)}</div>` : ''}${/^https?:\/\//.test(link) ? `<a class="plink" data-open="${esc(link)}">${esc(link)}</a>` : ''}
      <div class="muted">${waiting(P.st) ? 'Your changes are sent and waiting for a block.' : c.from_home ? 'Shown from another chain until you publish it on ARCADE.' : c.height != null ? `Published at block ${esc(c.height)} · ${on} address${on === 1 ? '' : 'es'} verified` : 'Not published yet: nobody sees it until you press Publish.'}</div>
    </div>
    <div class="sec"><h4>Edit</h4>
      <label class="muted">Picture</label>
      <div class="row">${avatarHtml(false)}<label class="btn grey filebtn">${P.pic || P.keep ? 'Change picture' : 'Choose a picture'}<input type="file" data-file="picture" accept="image/png,image/jpeg,image/webp,image/gif"></label>${P.pic || P.keep ? '<a class="muted" data-act="picoff">remove</a>' : ''}${P.pic ? `<span class="muted">${Math.ceil(P.pic.size / 1000)} kB</span>` : ''}</div>
      <label class="muted" for="p_name">Display name</label><input class="field" id="p_name" maxlength="64" value="${esc(f.name)}" autocomplete="off">
      <label class="muted" for="p_about">About</label><textarea class="field plain" id="p_about" maxlength="400" rows="3">${esc(f.about)}</textarea>
      <label class="muted" for="p_link">Link</label><input class="field" id="p_link" maxlength="200" placeholder="https://" value="${esc(f.link)}" autocomplete="off" spellcheck="false">
    </div>
    <div class="sec"><h4>Addresses on your card</h4><div class="muted">Each one is signed with its own key, so anyone can check it is yours. People can pay you on any of these chains by your @name.</div>
      <div class="list"><div class="it"><span class="grow">ARCADE<br><span class="mono muted" title="${esc(P.st.address)}">${esc(P.st.address.slice(0, 12))}…${esc(P.st.address.slice(-6))}</span></span><span class="ok">your profile's own</span></div>
      ${rows.map((r, i) => `<div class="it">${coinImg(r.coin)}<span class="grow">${esc(r.label ? `${r.label} · ${r.name}` : r.name)}<br><span class="mono muted" title="${esc(r.address)}">${esc(r.address.slice(0, 12))}…${esc(r.address.slice(-6))}</span></span><span class="pst">${said[r.state]}<a data-act="${r.state === 'removed' ? 'cardshow' : 'cardhide'}" data-i="${i}">${r.state === 'removed' ? 'show' : 'take off'}</a></span></div>`).join('')}</div></div>
    <div class="sec"><h4>Your other wallets</h4><div class="muted">Add a wallet you have elsewhere: it shows in your Wallet with its balance, and on your card.</div>${addHtml()}</div>
    <div class="sec pubbox"><div class="muted" id="p_cost">${esc(costText())}</div><div class="err ${P.tone}" id="p_msg">${esc(P.msg)}</div>
      <button class="btn full" data-act="publish" id="p_pub" ${P.busy || !t.what.length || short ? 'disabled' : ''}>${P.busy ? 'Publishing…' : c.height != null ? 'Publish changes' : 'Publish profile'}</button></div>`;
}

document.addEventListener('input', (e) => {
  const k = { p_name: 'name', p_about: 'about', p_link: 'link' }[e.target.id];
  if (!k) return;
  P.form[k] = e.target.value;
  P.dirty = true;
  renderSide(); // (what is being typed in stays as it is: renderSide)
});

// ---------------------------------------------------------------- followers (Arcade's People → Following · Followers)

const freshPeople = () => ({ tab: 'following', st: null, err: '', sug: null, sugErr: '', sugAt: 0, q: '', hits: null, finding: false, more: false, busy: '', msg: '', tone: '', cards: {} });
let F = freshPeople();
/** Someone as a follow names them: their @name on ARCADE, else # and their key's hash. */
const personKey = (p) => p.follow_key || p.tag || '#' + p.key;
const keysOf = (p) => [p.follow_key, p.tag, p.key && '#' + p.key].filter(Boolean);

async function loadPeople() {
  const f = F;
  if (f.loading) return;
  f.loading = true;
  if (!f.st) invoke('people_state', { kept: true }).then((st) => { if (f === F && !f.st) { f.st = st; renderSide(); } }).catch(() => {});
  if (!f.sug) invoke('people_suggested', { kept: true }).then((v) => { if (f === F && !f.sug) { f.sug = v; renderSide(); } }).catch(() => {});
  try {
    const st = await invoke('people_state');
    if (f !== F) return;
    if (f.tone === 'good' && !st.sent.length) f.msg = '';
    f.st = st;
    f.err = '';
    keepPeople(st.following);
  } catch (e) { if (f === F) f.err = String(e); }
  finally { f.loading = false; }
  if (f !== F) return;
  renderSide();
  if (!f.err && !f.sugBusy && S.side === 'wallet' && walletView.tab === 'people' && Date.now() - f.sugAt > checkEvery()) loadSuggested();
}
async function loadSuggested() {
  const f = F;
  f.sugBusy = true;
  try { const v = await invoke('people_suggested'); f.sug = v; f.sugErr = ''; f.sugAt = Date.now(); } catch (e) { f.sugErr = String(e); }
  f.sugBusy = false;
  if (f === F) renderSide();
}
// A follow just sent is looked for until it is in a block; new followers show by themselves too.
setInterval(() => {
  if (S.side !== 'wallet' || !walletView.addrs || walletView.tab !== 'people' || document.hidden || F.busy) return;
  if (F.err || (F.st && F.st.sent.length) || Date.now() - (F.seenAt || 0) > checkEvery()) { F.seenAt = Date.now(); loadPeople(); }
}, 20000);

let findTimer = null;
document.addEventListener('input', (e) => {
  if (e.target.id !== 'f_find') return;
  const f = F;
  f.q = e.target.value;
  clearTimeout(findTimer);
  const q = f.q.trim().replace(/^@/, '');
  if (q.length < 2) { f.hits = null; f.finding = false; return renderSide(); }
  findTimer = setTimeout(async () => {
    f.finding = true;
    renderSide();
    let r;
    try { r = await invoke('people_search', { q }); } catch (x) { r = String(x); }
    if (f !== F || f.q.trim().replace(/^@/, '') !== q) return; // typed on meanwhile
    f.finding = false;
    f.hits = r;
    renderSide();
  }, 350);
});

async function followOne(key, on) {
  const f = F, p = f.cards[key];
  if (!p || f.busy || !f.st) return;
  const who = p.tag ? '@' + p.tag : (p.profile && p.profile.n) || 'them';
  if (f.st.have != null && f.st.have < f.st.fee) { f.msg = `This costs about ${arcs(f.st.fee)} ARCADE and your ARCADE address has ${arcs(f.st.have)}: send it a little more first.`; f.tone = ''; return renderSide(); }
  if (!(await ask(on ? `Follow ${who}?` : `Stop following ${who}?`, `This is written on the ARCADE chain, where everyone can see who you follow.\n\nIt costs about ${arcs(f.st.fee)} ARCADE from your ARCADE address.`, on ? 'Follow' : 'Unfollow'))) return;
  if (f !== F) return;
  f.busy = key; f.msg = 'Signing and sending…'; f.tone = 'wait'; renderSide();
  try {
    const r = await invoke('people_follow', { target: key, on });
    if (!f.st.sent.some((s) => s.key === r.key)) f.st.sent.push({ key: r.key, on });
    f.msg = `${on ? 'Follow' : 'Unfollow'} sent for ${arcs(r.fee)} ARCADE. It counts once it's in a block, usually within a few minutes.`;
    f.tone = 'good';
  } catch (e) { f.msg = String(e); f.tone = ''; }
  f.busy = '';
  if (f !== F) return;
  renderSide();
  loadBalance('arctest', true);
}

/** A profile's picture once it has come (asked for when first shown), else their first letter. */
function faceOf(p) {
  const id = p.profile && p.profile.p, name = (p.profile && p.profile.n) || p.tag || '?';
  if (id && !FACES.has(id)) {
    FACES.set(id, '');
    invoke('profile_picture', { id }).then((u) => { FACES.set(id, u); renderSide(); }).catch(() => setTimeout(() => FACES.delete(id), 60000));
  }
  const u = id && FACES.get(id);
  return u ? `<img class="av" src="${esc(u)}" alt="">` : `<span class="av">${esc(name.replace(/^@/, '').slice(0, 1).toUpperCase())}</span>`;
}

function personHtml(p, following) {
  const k = personKey(p), keys = keysOf(p);
  F.cards[k] = p;
  const sent = F.st.sent.find((s) => keys.includes(s.key));
  const is = keys.some((x) => following.has(x));
  const back = F.st.followers.some((x) => x.address === p.address);
  const name = (p.profile && p.profile.n) || (p.tag ? '@' + p.tag : p.address.slice(0, 12) + '…');
  const runs = (p.runs || []).map((r) => `<span class="pill">${r === 'node' ? 'runs a node' : 'uses a browser'}</span>`).join('');
  const b = sent ? `<span class="muted fsent">${sent.on ? 'follow' : 'unfollow'} sent,<br>waiting for a block</span>`
    : `<button class="btn${is ? ' grey' : ''}" data-act="${is ? 'unfollow' : 'follow'}" data-k="${esc(k)}" ${F.busy ? 'disabled' : ''}>${F.busy === k ? 'Sending…' : is ? 'Unfollow' : back ? 'Follow back' : 'Follow'}</button>`;
  return `<div class="it person">${faceOf(p)}<span class="grow"><a data-act="person" data-a="${esc(p.address)}" title="See their page"><b>${esc(name)}</b></a>
    ${p.tag && name !== '@' + p.tag ? `<div class="gold">@${esc(p.tag)}</div>` : ''}<div class="muted">${+p.followers || 0} follower${+p.followers === 1 ? '' : 's'}${p.since ? ` · since block ${esc(p.since)}` : ''}</div>${runs ? `<div class="runs">${runs}</div>` : ''}</span>${b}</div>`;
}

function peopleHtml() {
  const head = walletHead(false);
  if (!F.st) {
    if (!S.wallet.tag && !S.mesh.handle) return `${head}<div class="sec"><h4>Followers</h4><div class="muted">Follow people on Arcade and see who follows you. It belongs to your @name: claim one first.</div><button class="btn full" style="margin-top:10px" data-act="vwallet">Get your @name</button></div>`;
    return `${head}<div class="sec">${F.err ? `<div class="err">${esc(F.err)}</div><button class="btn grey" data-act="fload">Try again</button>` : '<div class="muted">Reading your followers from the ARCADE chain…</div>'}</div>`;
  }
  const st = F.st, following = new Set(st.following.flatMap(keysOf));
  // (A follow on its way shows in the list already.)
  const on = st.sent.filter((s) => s.on && !following.has(s.key) && F.cards[s.key]).map((s) => F.cards[s.key]);
  const list = F.tab === 'following' ? [...on.map((p) => Object.assign({}, p, { runs: null })), ...st.following] : st.followers;
  const rows = (v) => `<div class="list">${v.map((p) => personHtml(p, following)).join('')}</div>`;
  const tab = (k, n, c) => `<button data-act="ftab" data-v="${k}" class="${F.tab === k ? 'on' : ''}">${n} <b>${c}</b></button>`;
  const sug = (F.sug || []).filter((p) => !keysOf(p).some((k) => following.has(k) || st.sent.some((s) => s.on && s.key === k)));
  const found = F.q.trim().replace(/^@/, '').length < 2 ? '' : F.finding || F.hits == null ? '<div class="muted">Looking…</div>' : typeof F.hits === 'string' ? `<div class="err">${esc(F.hits)}</div>` : F.hits.length ? rows(F.hits) : `<div class="muted">Nobody called “${esc(F.q.trim())}” yet.</div>`;
  return `${head}${keptNote(st, F.err)}
    <div class="sec"><input class="field" id="f_find" placeholder="Find people: a name or @name" value="${esc(F.q)}" autocomplete="off" spellcheck="false">${found}</div>
    ${F.msg ? `<div class="err ${F.tone}">${esc(F.msg)}</div>` : ''}
    <div class="sec"><div class="ftabs">${tab('following', 'Following', st.following.length)}${tab('followers', 'Followers', st.followers.length)}</div>
      ${list.length ? rows(list) : `<div class="muted">${F.tab === 'following' ? 'Nobody yet. Find someone above, or pick from the people below.' : 'No followers yet.'}</div>`}</div>
    <div class="sec"><h4>Suggested people to follow</h4><div class="muted">People with a registered @name who run a node or use a browser on the mesh.</div>
      ${F.sug ? (sug.length ? rows(F.more ? sug : sug.slice(0, 6)) : '<div class="muted" style="margin-top:8px">Nobody new right now.</div>') : F.sugErr ? `<div class="err">${esc(F.sugErr)}</div><button class="btn grey" data-act="fload">Try again</button>` : '<div class="muted" style="margin-top:8px">Looking on the mesh…</div>'}
      ${sug.length > 6 && !F.more ? `<button class="btn grey full" data-act="fmore">Show ${sug.length - 6} more</button>` : ''}</div>
    <div class="muted">Follows are records on the ARCADE chain, so every arcade counts the same followers. Each costs about ${arcs(st.fee)} ARCADE.</div>`;
}

/** A picture as a profile keeps it: 320 pixels square, so it costs little on the chain; an animation stays as it is. */
async function readPicture(file) {
  let blob = file;
  if (file.type !== 'image/gif') {
    const img = await createImageBitmap(file).catch(() => { throw new Error('That picture could not be read.'); });
    const n = Math.min(320, img.width, img.height), k = Math.min(img.width, img.height);
    const c = document.createElement('canvas');
    c.width = c.height = n;
    c.getContext('2d').drawImage(img, (img.width - k) / 2, (img.height - k) / 2, k, k, 0, 0, n, n);
    blob = await new Promise((r) => c.toBlob(r, 'image/webp', 0.86));
  }
  if (blob.size > 200000) throw new Error('Pick an animation under 200 kB: it is kept on the chain.');
  const url = await new Promise((r, no) => { const f = new FileReader(); f.onload = () => r(f.result); f.onerror = no; f.readAsDataURL(blob); });
  return { url, b64: url.slice(url.indexOf(',') + 1), size: blob.size };
}

async function publishProfile() {
  const t = toPublish();
  if (P.st.kept) { P.msg = 'Still checking the mesh: try again in a moment.'; P.tone = ''; return renderSide(); }
  if (!P.form.name.trim()) { P.msg = 'Write a display name first.'; P.tone = ''; return renderSide(); }
  if (!(await ask('Publish your profile?', `This puts ${t.what.join(', ')} on the ARCADE chain, where everyone can see it and it stays for good.\n\nIt costs about ${arcs(t.cost)} ARCADE from your ARCADE address.`, 'Publish'))) return;
  const p = P;
  p.busy = true; p.msg = 'Signing and sending…'; p.tone = 'wait'; renderSide();
  try {
    const r = await invoke('profile_publish', { name: p.form.name, about: p.form.about, link: p.form.link, keep: p.pic ? null : p.keep, picture: p.pic ? p.pic.b64 : null });
    if (p.pic && r.picture) { FACES.set(r.picture, p.pic.url); p.keep = r.picture; p.pic = null; }
    p.dirty = !!r.why;
    p.msg = r.why || `Sent for ${arcs(r.fee)} ARCADE. Everyone sees it once it's in a block, usually within a few minutes.`;
    p.tone = r.why ? '' : 'good';
  } catch (e) { p.msg = String(e); p.tone = ''; }
  p.busy = false;
  if (p !== P) return;
  await loadProfile();
  loadBalance('arctest', true);
}

async function addWallet(pick) {
  const g = (id) => ($(id) ? $(id).value : '');
  const d = P.add;
  if (!pick) Object.assign(d, { chain: g('a_chain'), name: g('a_name'), secret: g('a_secret'), kind: g('a_kind') });
  if (!d.secret.trim()) { d.err = 'Type its private key or its words.'; return renderSide(); }
  if (d.kind !== 'legacy' && !SEGWIT.includes(d.chain)) { d.err = `${chainOf(d.chain).name} has ordinary addresses only.`; return renderSide(); }
  d.busy = true; d.err = ''; renderSide();
  try {
    const r = await invoke('wallet_add', { chain: d.chain, secret: d.secret, kind: d.kind, name: d.name, pick: pick || null });
    if (r.choose) { Object.assign(d, { choose: r.choose, unit: r.unit, busy: false }); return renderSide(); }
    P.add = null;
    walletView.addrs = await invoke('wallet_addresses');
    toast('Wallet added');
    loadBalance(`${d.chain}:${r.address}`);
    d.secret = '';
    return loadProfile();
  } catch (e) { Object.assign(d, { err: String(e), busy: false, choose: null }); renderSide(); }
}

// What games and sites on a chain saved here (saves.rs): each by its own name, with what it seems to be.
let SAVES = null;
async function loadSaves() {
  try { SAVES = await invoke('saves_list'); } catch (e) { SAVES = []; }
  if (S.side === 'saves') renderSide();
}
const autoSwitch = () => `<label class="muted autosw"><input type="checkbox" id="s_autopay" ${S.settings.autopay_off === false ? 'checked' : ''}> Websites may ask to take small payments without asking me each time (off: every payment is asked, and every site's auto-approve stops)</label>`;
const savesBox = () => `<label class="muted"><input type="checkbox" id="s_saves" ${S.settings.saves !== false ? 'checked' : ''}> Use local storage for games: let games, pets and sites on chain save here</label>
  <div class="muted">A pet, a high score or a setting is then there the next time. It stays on this ${window.PHONE ? 'phone' : 'computer'}, each site sees only its own, and private tabs save nothing.</div>`;
const saveKind = (k) => /pet|tama|creature/i.test(k) ? 'Chain pet' : /(^|[._-])(hs|hi|best|top|score|highscore|snake)([._-]|$)|score/i.test(k) ? 'High score' : /mute|sound|sfx|vol|music|theme|lang|setting|option|pref|diff|[._-]ai$/i.test(k) ? 'Setting' : /lvl|level|save|progress|state|game/i.test(k) ? 'Game progress' : 'Saved data';
const chars = (n) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} kB` : `${(n / 1048576).toFixed(1)} MB`);
function savesHtml() {
  const row = (s, i) => {
    const [chain, name] = s.site.split('/'), insc = chain === 'insc', kinds = [...new Set(s.items.map((x) => saveKind(x.key)))].filter((k, n, l) => k !== 'Saved data' || l.length === 1);
    return `<details class="saved"><summary><b>${esc(s.title || (insc ? 'An inscription' : name))}</b><span class="muted">${insc ? `inscription ${esc(name.slice(0, 8))}…${esc(name.slice(-6))}` : `${esc(name)} · ${esc(chainOf(chain).name || chain)}`}</span>
      <span class="kinds">${kinds.map((k) => `<i>${k}</i>`).join('')}</span><span class="muted">${chars(s.size)} · saved ${esc(new Date(s.at * 1000).toLocaleString())}</span></summary>
      ${s.items.map((x, n) => `<div class="it"><span class="grow"><b>${saveKind(x.key)}</b> <span class="mono">${esc(x.key)}</span><br><span class="muted mono">${esc(x.text)}${x.size > x.text.length ? '…' : ''}</span></span><button class="btn grey" data-act="saveoff" data-n="${i}" data-k="${n}">Delete</button></div>`).join('')}
      <div class="row"><button class="btn grey" data-act="saveopen" data-n="${i}">Open it</button><button class="btn grey" data-act="saveoff" data-n="${i}">Delete all of this site</button></div></details>`;
  };
  return `<div class="sh"><h2>Saved games & sites</h2></div><div class="sec">${savesBox()}</div>
    ${SAVES === null ? '<div class="muted">Reading…</div>' : SAVES.length ? `${SAVES.map(row).join('')}<button class="btn grey" data-act="saveoff" data-n="all">Delete every save</button>` : '<div class="muted">Nothing is saved yet.</div>'}`;
}
// Settings › Password manager: the saved website logins, shown only after the user proves it's them (the wallet
// password; on the phone also the fingerprint, face or PIN). Forgotten again when the panel closes or after 5 minutes.
let PW = { list: null, never: [], shown: {}, err: '', state: null };
let pwTimer = 0;
const pwHost = (o) => o.replace(/^https?:\/\//, '');
function pwShut() {
  if (PW.list) PW = { list: null, never: [], shown: {}, err: '', state: null };
  clearTimeout(pwTimer);
}
async function pwOpen() {
  pwShut();
  PW.state = await invoke('pw_state').catch(() => null);
  renderSide();
  if ($('pw_gate') && !(window.pwQuick && window.pwQuick())) $('pw_gate').focus();
}
async function pwLoad() {
  const r = await invoke('pw_list');
  PW.list = r.logins || [];
  PW.never = r.never || [];
  PW.err = '';
  clearTimeout(pwTimer);
  pwTimer = setTimeout(() => { if (S.side === 'passwords') { pwShut(); pwOpen(); } }, 5 * 60 * 1000);
  renderSide();
}
window.pwLoad = pwLoad;
function pwHtml() {
  const head = `<div class="sh"><h2>Password manager</h2></div>
    <div class="sec"><label class="autosw"><input type="checkbox" id="s_pwoff"${S.settings.pw_off ? '' : ' checked'}> Offer to save passwords when I log in to a website</label></div>`;
  if (!S.wallet.exists) return head + '<div class="muted">Your saved passwords are locked with your wallet: make a wallet first (the Wallet panel).</div>';
  if (!PW.list) {
    const st = PW.state;
    return head + `<div class="sec"><div class="muted">${st ? `${st.logins} saved login${st.logins === 1 ? '' : 's'} on ${st.sites} site${st.sites === 1 ? '' : 's'}. ` : ''}Prove it's you to see them.</div>
      <input class="field" id="pw_gate" type="password" placeholder="Wallet password"><div class="err" id="pw_err">${esc(PW.err)}</div>
      <button class="btn" data-act="pwgate">Show my passwords</button></div>`;
  }
  const by = {};
  PW.list.forEach((l, i) => (by[l.origin] = by[l.origin] || []).push(i));
  const sites = Object.keys(by).sort((a, b) => pwHost(a).localeCompare(pwHost(b)));
  const row = (i) => {
    const l = PW.list[i];
    return `<div class="it pwrow"><span class="grow"><b style="overflow-wrap:anywhere">${l.user ? esc(l.user) : '<span class="muted">(no user name)</span>'}</b><br>
      <span class="mono" style="overflow-wrap:anywhere">${PW.shown[i] ? esc(l.pass) : '••••••••'}</span><br><span class="muted">saved ${esc(new Date(l.at * 1000).toLocaleDateString())}</span></span>
      <span class="pwbtns"><button class="btn grey" data-act="pwshow" data-i="${i}">${PW.shown[i] ? 'Hide' : 'Show'}</button><button class="btn grey" data-act="pwcopy" data-i="${i}">Copy</button><button class="btn grey" data-act="pwdel" data-i="${i}">Delete</button></span></div>`;
  };
  return head + (sites.length ? sites.map((o) => `<details class="saved"><summary><b>${esc(pwHost(o))}</b><span class="muted">${by[o].length} login${by[o].length === 1 ? '' : 's'}</span></summary>
      ${by[o].map(row).join('')}<div class="row"><button class="btn grey" data-act="pwsite" data-o="${esc(o)}">Open the site</button><button class="btn grey" data-act="pwdelsite" data-o="${esc(o)}">Delete this site's</button></div></details>`).join('')
      + '<button class="btn grey" data-act="pwdelall" style="margin-top:10px">Delete all passwords</button>' : '<div class="muted">No passwords are saved yet. Log in to a website and the browser offers to keep it.</div>')
    + (PW.never.length ? `<div class="sec"><h4>Never offered for</h4>${PW.never.map((o) => `<div class="it"><span class="grow">${esc(pwHost(o))}</span><button class="btn grey" data-act="pwunnever" data-o="${esc(o)}">Remove</button></div>`).join('')}</div>` : '');
}
const pwSure = (el) => {
  if (el.dataset.sure) return true;
  el.dataset.sure = '1';
  el.textContent = 'Sure? Press again to delete';
  setTimeout(() => { if (el.isConnected) renderSide(); }, 5000);
  return false;
};
const pwForget = async (origin, user) => {
  try { await invoke('pw_forget', { origin, user }); } catch (e) { PW.list = null; PW.err = 'Prove it\'s you again first.'; return renderSide(); }
  PW.shown = {};
  await pwLoad().catch(() => { PW.list = null; renderSide(); });
  PW.state = await invoke('pw_state').catch(() => PW.state);
};
const PWACTS = {
  pwopen() { S.side = null; openSide('passwords'); },
  async pwgate() {
    const pw = $('pw_gate') ? $('pw_gate').value : '';
    if (!pw) return $('pw_gate') && $('pw_gate').focus();
    try { await invoke('wallet_unlock', { password: pw }); await refreshWallet(); await pwLoad(); }
    catch (e) { PW.err = String(e); renderSide(); if ($('pw_gate')) $('pw_gate').focus(); }
  },
  pwshow(d) { PW.shown[d.i] = !PW.shown[d.i]; renderSide(); },
  async pwcopy(d) {
    const l = PW.list && PW.list[+d.i];
    if (!l) return;
    await navigator.clipboard.writeText(l.pass);
    toast('Password copied: it’s cleared from the clipboard in 30 seconds');
    setTimeout(() => navigator.clipboard.readText().then((t) => { if (t === l.pass) navigator.clipboard.writeText(''); }).catch(() => {}), 30000);
  },
  pwsite(d) { return newTab(d.o + '/', { mode: 'web2' }); },
  pwdel(d, el) { const l = PW.list[+d.i]; if (l && pwSure(el)) return pwForget(l.origin, l.user); },
  pwdelsite(d, el) { if (pwSure(el)) return pwForget(d.o, null); },
  pwdelall(d, el) { if (pwSure(el)) return pwForget(null, null); },
  async pwunnever(d) { await invoke('pw_never', { origin: d.o, on: false }); PW.never = PW.never.filter((o) => o !== d.o); renderSide(); },
  async pwnever(d) {
    await invoke('pw_never', { origin: d.o, on: true }).catch(() => {});
    toast('This site won’t be offered again. Change it in Settings › Password manager.');
    return answerSheet(+d.sheetId, false);
  },
};

let autoCache = {};
async function loadGrants() {
  try { grantsCache = await invoke('grants_list'); } catch (e) { grantsCache = {}; }
  try { autoCache = await invoke('autopay_list'); } catch (e) { autoCache = {}; }
  renderSide();
}

// An on-chain page's code is on the chain, whoever wrote it: what it asks gets a red warning, and its button wakes
// only after a few seconds, so the user reads first (and no click aimed at the page lands on it).
const ONCHAIN_WARN = '<div class="chainwarn"><b>⚠ This page is code on the blockchain.</b> Anyone can write one. Signing or paying what it asks could hand over your coins or inscriptions. Read everything below before you say yes.</div>';
const SHEET_WAIT = { onchain: 4000, psbt: 2500, other: 800 };
function sheetWait(a) {
  const d = a.details || {};
  if (!a.readyAt) a.readyAt = Date.now() + (d.onchain && a.kind !== 'unlock' ? SHEET_WAIT.onchain : a.kind === 'psbt' ? SHEET_WAIT.psbt : SHEET_WAIT.other);
  const left = a.readyAt - Date.now();
  if (left > 0) setTimeout(renderSide, left + 30);
  return left > 0;
}
const amt = (v, u) => `${esc(v)} ${esc(u || '')}`;
function psbtHtml(d, r, n, many) {
  const ins = (r.inputs || []).map((i) => `<tr class="${i.sign ? 'signs' : ''}"><td>${i.sign ? '<b>You sign</b>' : 'Not yours'}${i.hash ? ` <span class="muted">${esc(i.hash)}</span>` : ''}${i.reveal ? ' <span class="muted">(inscription reveal)</span>' : ''}<br><span class="mono">${esc(i.from || i.coin)}</span>${(i.holds || []).length ? `<div class="holdwarn">⚠ Carries ${i.holds.map((h) => `<span class="mono">${esc(h)}</span>`).join(', ')}: it goes with this coin</div>` : ''}${i.hash_words ? `<div class="muted">${esc(i.hash_words)}</div>` : ''}</td><td class="n">${i.amount != null ? amt(i.amount, d.unit) : '?'}</td></tr>`).join('');
  const outs = (r.outputs || []).map((o) => `<tr><td>${o.data ? 'Data on chain' : o.mine ? '<b>To you</b>' : 'To'}${o.listing_for != null ? ' <span class="muted">(your listing price)</span>' : ''}<br><span class="mono">${esc(o.to || '')}</span></td><td class="n">${amt(o.amount, d.unit)}</td></tr>`).join('');
  return `${many ? `<div class="lab">PSBT ${n + 1}</div>` : ''}${r.label ? `<div class="muted">The site calls it (not checked): <i>${esc(r.label)}</i></div>` : ''}
    <div class="psum">${esc(r.summary || '')}</div>
    <table><tr><td colspan="2" class="lab">Coins it spends</td></tr>${ins}<tr><td colspan="2" class="lab">Where it pays</td></tr>${outs}
    <tr><td>Network fee (whole transaction)</td><td class="n">${r.fee != null ? amt(r.fee, d.unit) : 'unknown'}</td></tr></table>
    ${(r.warn || []).map((w) => `<div class="warn">⚠ ${esc(w)}</div>`).join('')}`;
}

function sheetHtml(a) {
  const d = a.details || {};
  const locked = S.wallet.locked;
  let title = '', what = '', warn = '', ok = 'Approve';
  if (a.kind === 'connect') {
    title = `<span class="site">${esc(a.site)}</span> wants to connect`;
    // (Security review AB-16: what connecting hands over, all of it.)
    what = `It will see your <b>${esc(d.name)}</b> address and its balance${d.tag ? `, and your @name <b>@${esc(d.tag)}</b>` : ''}. It can ask you to sign or pay; each time you'll be asked here first.`;
    ok = 'Connect';
  } else if (a.kind === 'online') {
    // A game's rooms (rooms.rs): asked once per site.
    const me = d.tag ? '@' + esc(d.tag) : 'your ARCADE address';
    title = `<span class="site">${esc(a.site)}</span> wants to play online as ${me}`;
    what = `<table><tr><td>Game</td><td class="n">${esc(d.game)}</td></tr><tr><td>Shown to other players as</td><td class="n">${me}</td></tr></table><div class="muted" style="margin-top:8px">Other players in the same room see your ${d.tag ? '@name and ' : ''}ARCADE address, and what the game sends while you play. Nothing is paid or signed for the game: your wallet signs once to show the arcade the address is yours. Without this, the game plays offline or as a guest. You can take it back under Sites.</div>`;
    ok = 'Play online';
  } else if (a.kind === 'sign') {
    title = `<span class="site">${esc(a.site)}</span> asks you to sign`;
    what = `<div class="muted">With your ${esc(d.name)} key:</div><div class="mono">${esc(d.message)}</div>`;
    warn = 'Only sign words you understand. A signature proves this address is yours.';
    ok = 'Sign';
  } else if (a.kind === 'send') {
    title = d.sign_only ? `<span class="site">${esc(a.site)}</span> asks you to sign a payment` : `<span class="site">${esc(a.site)}</span> wants to send a transaction`;
    what = `${d.label ? `<div class="muted">The page calls it (not checked): <i>${esc(d.label)}</i></div>` : ''}<table>${(d.outputs || []).map((o) => o.data != null ? `<tr><td>Data on chain</td><td class="mono">${esc(o.text || o.data)}</td></tr>` : `<tr><td class="mono">${esc(o.to)}</td><td class="n">${esc(o.amount)} ${esc(d.unit)}</td></tr>`).join('')}
      <tr><td>Network fee</td><td class="n">${esc(d.fee)} ${esc(d.unit)}</td></tr><tr><td><b>Total from your wallet</b></td><td class="n">${esc(d.total)} ${esc(d.unit)}</td></tr></table>
      ${d.checked ? `<div class="muted">${d.checked > 1 ? `${esc(d.checked)} arcades checked that the coins it spends hold no inscriptions or tokens.` : 'Only one arcade could check the coins it spends, so your small coins, where inscriptions and tokens sit, are left out.'}</div>` : ''}`;
    warn = d.sign_only ? 'The site gets the signed payment and can send it whenever it likes: approve only what you mean to pay. Coins holding inscriptions are never spent.' : 'Once sent this can’t be undone. Coins holding inscriptions are never spent.';
    ok = d.sign_only ? 'Sign' : 'Send';
  } else if (a.kind === 'inscribe') {
    const n = (d.items || []).length;
    title = d.act ? `${esc(d.act)} on ${esc(d.name)}` : `Inscribe ${d.title ? esc(d.title) : n === 1 ? esc(d.items[0].name) : n + ' things'} on ${esc(d.name)}`;
    what = `<table>${(d.facts || []).map(([k, v]) => `<tr><td>${esc(k)}</td><td class="n" style="overflow-wrap:anywhere">${esc(v)}</td></tr>`).join('')}${(d.items || []).slice(0, 12).map((i) => `<tr><td>${i.text != null ? `<span class="mono">${esc(i.text)}</span>` : `${esc(i.name)}<br><span class="muted">${esc(i.type)}</span>`}</td><td class="n">${Number(i.bytes).toLocaleString()} bytes</td></tr>`).join('')}${n > 12 ? `<tr><td>and ${n - 12} more</td><td></td></tr>` : ''}
      ${(d.extra || []).map(([k, v]) => `<tr><td style="overflow-wrap:anywhere">${esc(k)}</td><td class="n">${esc(v)} ${esc(d.unit)}</td></tr>`).join('')}${d.act && !d.postage ? '' : `
      <tr><td>Goes to</td><td class="n">${d.own ? 'your own wallet' : `${d.to_name ? `<b>${esc(d.to_name)}</b><br>` : ''}<span class="mono">${esc(d.to)}</span><br>⚠ Make sure this is the right wallet`}</td></tr>`}
      <tr><td>Network fees, ${esc(d.transactions)} transaction${d.transactions === 1 ? '' : 's'}</td><td class="n">${esc(d.fee)} ${esc(d.unit)}</td></tr>${d.postage ? `<tr><td>Stays with ${d.keeps ? esc(d.keeps) : `the inscription${n === 1 ? '' : 's'}`}</td><td class="n">${esc(d.postage)} ${esc(d.unit)}</td></tr>` : ''}
      <tr><td><b>Total from your wallet</b></td><td class="n">${esc(d.total)} ${esc(d.unit)}</td></tr></table>
      <div class="muted">${d.checked > 1 ? `${esc(d.checked)} arcades checked that the coins it spends hold no inscriptions or tokens.` : 'Only one arcade could check the coins it spends, so your small coins, where inscriptions and tokens sit, are left out.'}</div>`;
    warn = `${d.test ? '' : `This spends real ${esc(d.unit)}. `}${d.act && !d.postage ? 'It can\'t be taken back.' : `${d.act ? 'It' : 'An inscription'} is public and permanent: it can't be changed or taken down.`}`;
    ok = esc(d.act || 'Inscribe');
  } else if (a.kind === 'psbt') {
    const list = d.psbts || [];
    title = `<span class="site">${esc(a.site)}</span> asks you to sign ${list.length > 1 ? list.length + ' transactions' : 'a transaction'} on ${esc(d.name)}`;
    what = list.map((r, n) => psbtHtml(d, r, n, list.length > 1)).join('<hr>');
    // (Up to 500 on one yes, psbtsign.rs MOST_PSBTS: above 20 the sheet asks if they're sure, beside the buttons.)
    warn = `${list.length > 20 ? `<b>You are signing ${list.length} transactions at once. Are you sure?</b> ` : ''}${d.test ? '' : `This is real ${esc(d.unit)}. `}The site gets what you sign and can send it whenever it likes. Nothing is sent from here.`;
    ok = list.length > 1 ? `Sign all ${list.length}` : 'Sign';
  } else if (a.kind === 'split') {
    title = `<span class="site">${esc(a.site)}</span> wants to split one of your coins`;
    what = `<table><tr><td>${Number(d.inputs) > 1 ? `${esc(d.inputs)} coins, joined` : 'Coin'}</td><td class="n">${esc(d.amount)} ${esc(d.unit)}</td></tr><tr><td>Into</td><td class="n"><b>${esc(d.n)} coins of about ${esc(d.each_amount)} ${esc(d.unit)}</b></td></tr><tr><td>Network fee, out of the coin</td><td class="n">${esc(d.fee_amount)} ${esc(d.unit)}</td></tr></table>
      <div class="muted">Every new coin goes to your own address: nothing leaves your wallet but the fee. They can be spent once the split is in a block.</div>`;
    warn = `${d.onchain ? 'An on-chain page asks this. ' : ''}Once sent it can't be undone.`;
    ok = 'Split';
  } else if (a.kind === 'item') {
    // (A label is our own text: in bold when it's the sum that matters.)
    const row = (k, v) => `<tr><td>${/^<b>[^<]*<\/b>$/.test(k) ? `<b>${esc(k.slice(3, -4))}</b>` : esc(k)}</td><td class="n" style="overflow-wrap:anywhere">${v}</td></tr>`;
    const u = esc(d.unit || 'DOGE');
    if (d.act === 'signListing') {
      title = `<span class="site">${esc(a.site)}</span> wants to list your ${d.map ? 'world' : 'item'} for sale`;
      what = `<table>${row(d.map ? 'Map' : 'Item', esc(d.name))}${d.map ? row('World', `your save, version ${esc(d.rev)}`) : ''}${row('Price', `${esc(d.price)} ${u}`)}${row('Market fee, to the game', `${esc(d.fee)} ${u}`)}${row('<b>You get when it sells</b>', `<b>${esc(d.get)} ${u}</b>`)}</table>
        <div class="muted">You sign an offer: whoever buys must pay you exactly this to take the ${d.map ? 'map with this world' : 'item'}. Nothing is sent now. To take it off sale, delist it (it moves back to your own address).${d.map ? ' Saving again on this map ends the listing.' : ''}</div>`;
      warn = 'Anyone can complete this offer until you delist the item.';
      ok = 'Sign offer';
    } else if (d.act === 'mintItem') {
      title = `<span class="site">${esc(a.site)}</span> wants you to mint an item`;
      what = `<table>${row('Item', esc(d.name))}${row("Price, to the game's maker", `${esc(d.price)} ${u}`)}${row(d.joins ? 'Network fees, 2 transactions (your coins are joined first)' : 'Network fee', `${esc(d.network)} ${u}`)}${row('<b>Total from your wallet</b>', `<b>${esc(d.total)} ${u}</b>`)}</table>
        <div class="muted">The item comes to your own address in the same transaction that pays the game's maker. If someone else's mint of this item reaches the network first, nothing is spent and you can mint another.</div>`;
      warn = `${d.test ? 'A test item. ' : `This spends real ${u}. `}Once sent it can't be undone.`;
      ok = 'Mint';
    } else if (d.act === 'buyListing') {
      title = `<span class="site">${esc(a.site)}</span> wants you to buy ${d.map ? 'a world' : 'an item'}`;
      what = `<table>${row(d.map ? 'Map' : 'Item', esc(d.name))}${d.map ? row('Built by', `<span class="mono">${esc(d.built_by)}</span> (version ${esc(d.rev)})`) : ''}${row('Price', `${esc(d.price)} ${u}`)}${row('Of it, the market fee to the game', `${esc(d.fee)} ${u}`)}${row('Seller', `<span class="mono">${esc(d.seller)}</span>`)}${row(d.joins ? 'Network fees, 2 transactions (your coins are joined first)' : 'Network fee', `${esc(d.network)} ${u}`)}${row('<b>Total from your wallet</b>', `<b>${esc(d.total)} ${u}</b>`)}</table>
        <div class="muted">The ${d.map ? 'map, with the world you were shown,' : 'item'} comes to your own address in the same transaction that pays the seller. ${Number(d.checked) > 1 ? `${esc(d.checked)} arcades checked that the coins it spends hold no inscriptions or tokens.` : 'Only one arcade could check your coins, so your small coins are left out.'}</div>`;
      warn = `${d.test ? '' : `This spends real ${u}. `}Once sent it can't be undone.`;
      ok = 'Buy';
    } else {
      const fee = d.act === 'payItemFee';
      title = fee ? `<span class="site">${esc(a.site)}</span> wants you to pay a market fee` : `<span class="site">${esc(a.site)}</span> wants to send ${esc(d.what || 'an inscription')}`;
      what = `<table>${row('What', esc(d.what || ''))}${row('Goes to', d.to_own || fee ? 'your own address' : `<span class="mono">${esc(d.to)}</span><br>⚠ Make sure this is the right wallet`)}${fee ? row(`Market fee, to the game${d.sold_for ? ` (it sold for ${esc(d.sold_for)} ${u})` : ''}`, `${esc(d.pay)} ${u}`) : ''}${row('Network fee', `${esc(d.fee)} ${u}`)}</table>
        ${(d.notes || []).map((n) => `<div class="muted">${esc(n)}</div>`).join('')}`;
      warn = fee ? 'Once paid, it can be used and sold again.' : d.to_own ? 'It stays yours: this takes it off sale.' : 'Once sent it can\'t be undone.';
      ok = fee ? 'Pay' : 'Send';
    }
  } else if (a.kind === 'autopay') {
    title = `<span class="site">${esc(a.site)}</span> asks to take payments without asking you`;
    what = `<table><tr><td>Each payment, fee included, up to</td><td class="n">${amt(d.each, d.unit)}</td></tr><tr><td>In any 24 hours, up to</td><td class="n">${amt(d.day, d.unit)}</td></tr></table>
      <div class="muted">Payments under these go straight through, with a note at the bottom of the window. Anything bigger, any signature and any PSBT is still asked here. Turn it off any time in Connected sites, or for every site in Settings.</div>`;
    warn = 'Only allow a site you trust: it can spend up to the daily amount without asking.';
    ok = 'Allow';
  } else if (a.kind === 'pwsave') {
    title = d.update ? `Update your saved password for <span class="site">${esc(a.site)}</span>?` : `Save your password for <span class="site">${esc(a.site)}</span>?`;
    what = `<table><tr><td>User name</td><td class="n" style="overflow-wrap:anywhere">${d.user ? esc(d.user) : '<span class="muted">(none)</span>'}</td></tr><tr><td>Password</td><td class="n">••••••••</td></tr></table>
      <div class="muted">Kept locked with your wallet: filled in on this site's login page next time. See or delete it in Settings › Password manager.</div>`;
    ok = d.update ? 'Update' : 'Save';
  } else if (a.kind === 'unlock' && d.login) {
    title = `Fill in your login for <span class="site">${esc(a.site)}</span>?`;
    what = `Your saved passwords are locked with your wallet. Unlock it ${esc(d.why || '')}.`;
    ok = 'Unlock';
  } else if (a.kind === 'unlock') {
    title = `<span class="site">${esc(a.site)}</span> needs your wallet`;
    what = `Unlock your wallet ${esc(d.why || '')}. You'll see exactly what it asks before anything happens.`;
    ok = 'Unlock';
  }
  const wait = sheetWait(a);
  // What it comes to, just above the buttons: seen without scrolling to the end of the details.
  const u = esc(d.unit || 'DOGE');
  const sum = d.total != null ? `Total from your wallet: <b>${esc(d.total)} ${u}</b>`
    : a.kind === 'item' && d.act === 'signListing' && d.get != null ? `You get when it sells: <b>${esc(d.get)} ${u || 'DOGE'}</b>`
    : a.kind === 'split' && d.fee_amount != null ? `Network fee: <b>${esc(d.fee_amount)} ${u}</b>` : '';
  return `<div class="sheet${d.onchain ? ' onchain' : ''}" data-sheet="${a.id}">${d.onchain && a.kind !== 'unlock' ? ONCHAIN_WARN : ''}<h3>${title}</h3><div class="what${a.kind === 'psbt' ? ' tall' : ''}">${what}</div>${warn ? `<div class="warn">${warn}</div>` : ''}
    <div class="sfoot">${sum ? `<div class="stotal">${sum}</div>` : ''}
    ${locked ? `<input class="field" type="password" data-pw="${a.id}" placeholder="Wallet password">` : ''}
    <div class="err" data-err="${a.id}"></div>
    <div class="acts">${a.kind === 'pwsave' ? `<button class="btn grey" data-act="pwnever" data-sheet-id="${a.id}" data-o="${esc(d.origin || '')}">Never for this site</button>` : ''}<button class="btn grey" data-deny="${a.id}">${a.kind === 'pwsave' ? 'Not now' : 'Cancel'}</button><button class="btn" data-ok="${a.id}"${wait ? ' disabled' : ''}>${wait ? 'Read it first…' : ok}</button></div></div></div>`;
}

// ---------------------------------------------------------------- approval sheets (a computer)
// What a page asks of the wallet floats over the top right of that page, in a layer of its own above it (sheet_show,
// ui/sheet.html), as wide as it needs up to 560 px and as tall as what it shows: the page keeps its width and nothing
// scrolls sideways. The frame keeps the real sheets (#sheets, unseen) and acts on them; the layer passes back clicks,
// what is typed and Enter. A phone shows them in the side panel as before.
const SHEET_W = 400;
let SHEETL = null, sheetKey = '', sheetN = 0;
if (!window.PHONE) { document.body.append($('sheets')); $('sheets').classList.add('layered'); }
function drawSheets() {
  if (window.PHONE) return;
  const el = $('sheets');
  if (!S.approvals.length) {
    if (sheetKey) { sheetKey = ''; invoke('sheet_hide', { gen: ++sheetN }).catch(() => {}); }
    return;
  }
  // (Full screen, a game's say: the sheets float at the top right of the whole screen, and it stays full screen.)
  const top = S.full && !S.reveal ? 0 : chromeTop(), right = window.innerWidth - (S.side && !S.full ? SIDE_W : 0);
  const w = Math.round(Math.max(280, Math.min(SHEET_W, right - 24)));
  el.style.width = w + 'px';
  const h = Math.round(Math.min(el.scrollHeight, window.innerHeight - top - 24));
  const x = Math.round(right - w - 12), y = Math.round(top + 12);
  const html = el.innerHTML, first = !sheetKey;
  const key = [x, y, w, h, html].join('|');
  if (key === sheetKey) return;
  sheetKey = key;
  if (SHEETL) emitTo(SHEETL, 'sheet-html', { html, css: LOOK.css, focus: first });
  invoke('sheet_show', { x, y, w, h, gen: ++sheetN })
    .then((l) => { if (l && l !== SHEETL) { SHEETL = l; emitTo(l, 'sheet-html', { html: $('sheets').innerHTML, css: LOOK.css, focus: true }); } })
    .catch(() => {});
}
listen('sheet-ready', ({ payload: p }) => {
  if (p && p.label) SHEETL = p.label;
  if (SHEETL && S.approvals.length) emitTo(SHEETL, 'sheet-html', { html: $('sheets').innerHTML, css: LOOK.css, focus: true });
});
const sheetPart = (i) => $('sheets').querySelectorAll('*')[i];
listen('sheet-click', ({ payload: p }) => { const el = sheetPart(p.i); if (el) el.click(); });
listen('sheet-input', ({ payload: p }) => {
  const f = sheetPart(p.i);
  if (!f) return;
  if (f.type === 'checkbox' || f.type === 'radio') f.checked = p.checked; else f.value = p.value;
  f.dispatchEvent(new Event('change', { bubbles: true }));
});
listen('sheet-enter', ({ payload: p }) => {
  const f = sheetPart(p.i), sh = f && f.closest('[data-sheet]'), ok = sh && sh.querySelector('[data-ok]');
  if (ok && !ok.disabled) ok.click();
});

// The side panel is drawn again every few seconds (the mesh status): only when it changed, and what the user has
// typed, ticked or is typing in stays.
let sideHtml = '', sheetsHtml = '';
function renderSide() {
  keepGlance();
  const sh = S.approvals.map(sheetHtml).join('');
  if (sheetsHtml !== sh) $('sheets').innerHTML = sheetsHtml = sh;
  drawSheets();
  const b = $('sidebody');
  const tmp = document.createElement('div');
  const html = sideMarkup(tmp);
  if (html !== undefined) tmp.innerHTML = html;
  if (askBox && S.side) tmp.insertAdjacentHTML('afterbegin', askHtml());
  // Unchanged since it was last drawn: leave it (and any message or half-typed field in it) alone.
  if (tmp.innerHTML === sideHtml) return;
  sideHtml = tmp.innerHTML;
  const kept = {};
  b.querySelectorAll('input[id],textarea[id],select[id]').forEach((f) => { kept[f.id] = f.type === 'checkbox' ? f.checked : f.value; });
  const focus = document.activeElement && b.contains(document.activeElement) ? document.activeElement : null;
  const fid = focus && focus.id, sel = focus && 'selectionStart' in focus ? [focus.selectionStart, focus.selectionEnd] : null;
  const at = threadAt();
  const held = $('w_hold');
  b.innerHTML = sideHtml;
  // (The lists under a coin are drawn by themselves: their pictures stay.)
  if (held && $('w_hold') && held.dataset.row === walletView.row) $('w_hold').replaceWith(held);
  fillHold();
  for (const [id, v] of Object.entries(kept)) {
    const f = b.querySelector('#' + CSS.escape(id));
    if (!f) continue;
    if (f.type === 'checkbox') f.checked = v; else if (v) f.value = v;
  }
  if (fid) { const f = b.querySelector('#' + CSS.escape(fid)); if (f) { f.focus(); if (sel) try { f.setSelectionRange(sel[0], sel[1]); } catch (_) {} } }
  afterSide(at);
}

function sideMarkup(b) {
  if (!S.side) { b.innerHTML = S.approvals.length ? '' : ''; return; }
  if (S.side === 'wallet') return (b.innerHTML = walletHtml());
  if (S.side === 'info') { loadInfo(); return (b.innerHTML = infoHtml()); }
  if (S.side === 'history') return (b.innerHTML = historyHtml());
  if (S.side === 'downloads') {
    return (b.innerHTML = `<div class="sh"><h2>Downloads</h2></div><div class="list">${S.downloads.map((d) => `<div class="it"><span class="grow">${esc((d.path || d.url).split(/[\\/]/).pop())}<br><span class="muted">${esc(d.state)} · ${esc(d.path || '')}</span></span></div>`).join('') || '<div class="muted">Files you download go to your Downloads folder.</div>'}</div>`);
  }
  if (S.side === 'sites') {
    const g = Object.entries(grantsCache);
    const autos = (o) => (autoCache[o] || []).map((x) => `<div class="autorow"><span class="grow">Auto-approve on ${esc(x.chain)}: up to ${esc(x.each)} each, ${esc(x.day)} a day <span class="muted">(${esc(x.left)} left today)</span></span><button class="btn grey" data-autooff="${esc(o)}" data-ac="${esc(x.chain)}">Turn off</button></div>`).join('');
    return (b.innerHTML = `<div class="sh"><h2>Connected sites</h2></div><div class="muted">Sites that can see your wallet addresses. They still ask you before signing or paying, unless you let one take small payments by itself.</div>
      ${autoSwitch()}
      <div class="list">${g.map(([o, cs]) => `<div class="it"><span class="grow">${esc(o)}<br><span class="muted">${esc(cs.map((x) => (x === 'online' ? 'plays online' : x)).join(', '))}</span></span><button class="btn grey" data-revoke="${esc(o)}">Disconnect</button></div>${autos(o)}`).join('') || '<div class="muted" style="margin-top:10px">No sites connected.</div>'}</div>`);
  }
  if (S.side === 'saves') return (b.innerHTML = savesHtml());
  if (S.side === 'passwords') return (b.innerHTML = pwHtml());
  if (S.side === 'settings') {
    const m = S.mesh;
    return (b.innerHTML = `<div class="sh"><h2>Mesh & settings</h2></div>
      ${updateHtml()}
      <div class="sec"><h4>Arcade mesh</h4><div>${m.state === 'linked' ? `Linked to <b>${esc(arcadeName(m))}</b>` : esc(m.state || 'connecting')}</div>
      ${m.state === 'linked' && m.node_version ? `<div class="muted">Arcade ${esc(m.node_version)}</div>` : ''}
      <div class="muted">Answers: ${m.answered || 0}${(m.chains || []).length ? ' · chains it keeps: ' + esc(m.chains.map((c) => c.key).join(', ')) : ''}</div>
      <div class="muted">Only arcades whose operator has a registered @name are used: the mesh shares everything with those.</div>
      ${m.error && m.state !== 'linked' ? `<div class="err">${esc(noAddr(m.error))}</div>` : ''}
      <div class="muted" style="margin-top:8px">This browser's mesh id</div><div class="mono">${esc(m.id || '')}</div></div>
      <div class="sec"><h4>Default browser</h4>${S.isDefault ? '<div>✓ Links from other apps open here</div>' : `<button class="btn grey" data-act="setdefault">Set as default browser</button>
      <div class="muted">${window.PHONE ? 'Links from other apps then open here.' : 'Windows Settings opens: press <b>Set default</b> at the top there. Links from other apps then open here.'}</div>`}</div>
      <div class="sec"><h4>Run in background</h4><label class="muted"><input type="checkbox" id="s_back" ${S.settings.background ? 'checked' : ''}> Run in background: keep running when I close the window</label>
      <div class="muted">An icon by the clock shows the mesh and any inscription going out. Click it, or the browser's shortcut, to open the window again; right-click it to quit.</div>
      ${m.jobs && m.jobs.active ? `<div>Inscribing: ${m.jobs.sent} of ${m.jobs.total} pieces sent, ${m.jobs.mined} in blocks. <a data-m="jobs">See jobs</a></div>` : ''}</div>
      <div class="sec"><h4>Arcade on this computer (not the same as Run in background)</h4><label class="muted"><input type="checkbox" id="s_local" ${m.use_local ? 'checked' : ''}> Use the Arcade running on this computer first (127.0.0.1:8421)</label>
      <div class="muted">Off: the browser stands alone and links to arcades on the internet, as on a computer without Arcade.</div></div>
      <div class="sec"><h4>Your arcades</h4><div class="muted">Tried first (after the one on this computer, when that's on). They need a registered @name too. One per line: host:port or wss://host/mesh</div>
      <textarea class="field" id="peers">${esc((m.peers || []).join('\n'))}</textarea><button class="btn" data-act="peers">Save and reconnect</button></div>
      <div class="sec"><h4>Developer: one arcade only</h4><div class="muted">For testing a build of Arcade: the browser links to this arcade and no other (it still needs a registered @name). Empty: the mesh as usual. Takes effect when the browser starts again.${m.dev_now ? ' <b>On now.</b>' : ''}</div>
      <input class="field mono" id="dev_arcade" placeholder="127.0.0.1:8421" value="${esc(m.dev_arcade || '')}"><button class="btn grey" data-act="devarcade">Save</button></div>
      ${window.PHONE ? '' : `<div class="sec"><h4>Developer: freeze log</h4><label class="muted"><input type="checkbox" id="s_freezelog" ${S.settings.freeze_log === true ? 'checked' : ''}> Record a freeze log: if the window stops answering, or the browser stops by itself, its last steps are written to freeze.log</label>
      <div class="muted">For testing your sites and the browser. Off by default. Steps have fixed names (“tab: making”): never an address, a page or anything typed, and the log is never sent anywhere. Takes effect when the browser starts again.</div>
      <button class="btn grey" data-act="freezelog">Show the log</button><pre class="mono" id="freezelog_text" style="white-space:pre-wrap;max-height:240px;overflow:auto" hidden></pre></div>`}
      ${window.PHONE ? '' : arcadeIdHtml(m.node_wallet, m.arcade_id)}
      ${lookHtml()}
      ${relayHtml()}
      <div class="sec"><h4>At start</h4><label class="muted"><input type="checkbox" id="s_welcome" ${S.settings.welcome === false ? '' : 'checked'}> Open the welcome guide when the browser starts</label></div>
      <div class="sec"><h4>Games and sites on chain</h4>${savesBox()}
      <button class="btn grey" data-m="saves">See what is saved</button></div>
      <div class="sec" id="cachesec">${cacheHtml()}</div>
      <div class="sec"><h4>Search engine (Web2)</h4><div class="muted">DuckDuckGo: no tracking.</div></div>
      <div class="sec"><h4>Privacy</h4><div class="muted">Your logins and cookies stay on this computer, kept by the browser engine in your Windows profile. Web3 pages run in their own sandbox and can't read web2 cookies. On-chain pages you open are kept in the Web3 cache (above) so they open fast next time; private tabs keep nothing, there or anywhere. No telemetry.</div>
      <button class="btn grey" data-act="clearhist">Clear history</button></div>
      <div class="sec"><h4>Wallet</h4><label class="muted">Check balances every <select class="field inl" id="s_every">${CHECK_CHOICES.map((m) => `<option value="${m}"${checkEvery() === m * 60000 ? ' selected' : ''}>${m} minute${m === 1 ? '' : 's'}</option>`).join('')}</select></label>
        <div class="muted">Also while the wallet is locked: your balances and profile are read again by address, no password needed. ↻ beside a chain checks it at once.</div>
        <label class="muted" style="display:block;margin-top:10px">Lock the wallet after <select class="field inl" id="s_lock">${LOCK_CHOICES.map((m) => `<option value="${m}"${lockAfter() === m ? ' selected' : ''}>${m} minutes</option>`).join('')}</select> unused</label>
        <div class="muted">Unused means nothing signed or sent; the browser checking balances doesn't count. The node's wallet locks too: its words go from memory, and Unlock reads them from the node again.</div></div>
      <div class="sec"><h4>Password manager</h4><div class="muted">Website logins the browser kept for you, locked with your wallet.</div>
      <button class="btn grey" data-act="pwopen">Password manager</button></div>`);
  }
}

// The @name: claimed on ARCADE as Arcade claims it (the ARCADE testnet is the live ARCADE network until 2027-01-01),
// or one this wallet already holds.
function tagHtml(w, addrs) {
  const arc = addrs.find((a) => a.chain === 'arctest');
  const bal = walletView.bal.arctest;
  const proven = S.mesh.handle;
  const state = proven ? `<div class="ok">Proven on the mesh as <b>@${esc(proven)}</b>: arcades share inscriptions, tokens and names with you.</div>`
    : w.tag && S.mesh.handle_why ? `<div class="muted"><b>@${esc(w.tag)}</b>: ${esc(S.mesh.handle_why)}</div>`
    : w.tag ? `<div class="muted"><b>@${esc(w.tag)}</b>: checking on the mesh…</div>` : '';
  return `<div class="sec"><h4>Your Arcade @name</h4>${state}
      ${proven ? '' : `${firstHtml(arc)}<div class="muted">Web3 opens once you have a registered @name. <b>1.</b> Get your first ARCADE above, or send a little ARCADE to your ARCADE address below. <b>2.</b> Type the name you want and check it. <b>3.</b> Claim it: it costs only the network fee, a fraction of an ARCADE.</div>
      <div class="row"><input class="field" id="w_tag" placeholder="@name (2 to 24: a-z, 0-9, _)" value="${esc(w.tag ? '@' + w.tag : '')}" autocomplete="off" spellcheck="false"><button class="btn grey" data-act="tagcheck">Check</button></div>
      ${arc ? `<div class="muted">Pays from your ARCADE address <span class="mono" id="w_arcaddr">${esc(arc.address)}</span> <a data-act="copyarc">copy</a>${qrHtml(arc.address, 'ARCADE')}Balance: ${bal && bal.amount != null ? esc(bal.amount) + ' ' + esc(arc.unit) : bal && bal.error ? esc(bal.error) : '…'}</div>` : ''}
      <div class="err ${walletView.tagTone || ''}" id="w_tagerr">${esc(walletView.tagMsg || '')}</div>
      <button class="btn full" data-act="tagclaim">Claim this @name</button>
      <span class="back" data-act="tag">I already own this name (claimed with these 12 words)</span>`}</div>`;
}

function walletHtml() {
  const w = S.wallet;
  if (walletView.words && !walletView.check) {
    return `<div class="sh"><h2>Your 12 words</h2></div>
      <div class="muted">Write these down on paper, in order, and keep them safe. They are your wallet: anyone with them has your coins, and without them a lost computer means lost coins. They are the same words Arcade uses.</div>
      <div class="words">${walletView.words.split(' ').map((x, i) => `<span><i>${i + 1}</i>${esc(x)}</span>`).join('')}</div>
      <button class="btn full" data-act="written">I've written them down</button>
      <span class="back" data-act="cancelnew">Cancel</span>`;
  }
  if (walletView.words) {
    const miss = walletView.check;
    return `<div class="sh"><h2>Check your words</h2></div>
      <div class="muted">Fill in the missing words from your paper, then choose a password for this computer.</div>
      <div class="words">${walletView.words.split(' ').map((x, i) => miss.includes(i) ? `<span class="gap"><i>${i + 1}</i><input id="w_m${i}" autocomplete="off" spellcheck="false"></span>` : `<span><i>${i + 1}</i>${esc(x)}</span>`).join('')}</div>
      <input class="field" id="w_pw" type="password" placeholder="Password (8+ characters)"><input class="field" id="w_pw2" type="password" placeholder="Password again">
      <div class="err" id="w_err"></div><button class="btn full" data-act="create2">Make my wallet</button>
      <span class="back" data-act="showwords">Show the words again</span> · <span class="back" data-act="cancelnew">Cancel</span>`;
  }
  if (!w.exists && S.pending && S.pending.made && !walletView.importing) {
    const F1 = walletView.first || (walletView.first = { words: null, step: 'see' });
    if (F1.step === 'type') {
      return `<div class="sh"><h2>Type your words back</h2></div>
        <div class="muted">Step 2 of 2. Fill in the 4 missing words from your paper, then choose a password for this ${document.documentElement.dataset.phone ? 'phone' : 'computer'}.</div>
        <div class="words typeback">${F1.all.split(' ').map((x, i) => F1.picks.includes(i) ? `<span class="gap"><i>${i + 1}</i><input id="w_t${i}" autocomplete="off" autocapitalize="none" spellcheck="false"></span>` : `<span><i>${i + 1}</i>${esc(x)}</span>`).join('')}</div>
        <input class="field" id="w_pw" type="password" placeholder="Password (8+ characters)"><input class="field" id="w_pw2" type="password" placeholder="Password again">
        <div class="err" id="w_err"></div><button class="btn full" data-act="firstsave">Save my wallet</button>
        <span class="back" data-act="firstback">Show the words again</span>`;
    }
    const shown = !!F1.words;
    return `<div class="sh"><h2>Your wallet is ready</h2></div>
      <div class="muted">The browser made a wallet for you: one wallet for ARCADE, Dogecoin, Pepecoin, Litecoin and every Arcade chain. Step 1 of 2: write down its 12 words on paper, in order. They are the only way to get your wallet back: anyone with them has your coins, so never type them into a website or share them.</div>
      <div class="words secret${shown ? '' : ' hid'}" ${shown ? '' : 'data-act="firstshow" role="button" tabindex="0" title="Show the 12 words"'}>${(shown ? F1.words.split(' ') : Array(12).fill('••••••')).map((x, i) => `<span><i>${i + 1}</i>${esc(x)}</span>`).join('')}${shown ? '' : '<b class="reveal">Click to show your 12 words</b>'}</div>
      ${shown ? '<span class="back" data-act="firsthide">Hide the words</span>' : ''}
      <button class="btn full" data-act="firstwritten" ${shown ? '' : 'disabled'}>I have written these down</button>
      <div class="sec"><h4>Already use Arcade?</h4><span class="back" data-act="firstimport">Use my existing 12 words instead</span></div>`;
  }
  if (!w.exists) {
    return `<div class="sh"><h2>Wallet</h2></div>${S.pending && S.pending.made ? '<span class="back" data-act="firstnew">← Back to the wallet made for you</span>' : ''}
      <div class="muted">One wallet for every Arcade chain: ARCADE, Dogecoin, Pepecoin, Litecoin and more. The same 12 words as Arcade, so the same addresses and @name.</div>
      ${S.pending && S.pending.made ? '' : '<div class="sec"><h4>New here</h4><button class="btn full" data-act="create">Make a new wallet</button></div>'}
      <div class="sec"><h4>Already use Arcade?</h4><div class="muted">Type your Arcade wallet's 12 words to use the same wallet here. They stay on this computer, encrypted with your password.</div>
      <textarea class="field" id="w_words" placeholder="your 12 words"></textarea>
      <input class="field" id="w_pw" type="password" placeholder="A password for this computer (8+ characters)">
      <label class="muted"><input type="checkbox" id="w_std"> My wallet uses standard paths (Arcade's “standard” key scheme)</label>
      <div class="err" id="w_err"></div><button class="btn full" data-act="import">Use these words</button></div>`;
  }
  if (w.locked && w.node) {
    return `${walletHead(true)}
      <div class="sec"><h4>The wallet of the Arcade on this computer</h4><div class="muted">The browser uses your node's wallet and @name (Settings → Use my node's wallet). It opens by itself when the node answers.</div>
      <div class="err" id="w_err"></div><button class="btn full" data-act="unlock">Open it from the node</button></div>`;
  }
  if (w.locked) {
    // Locked: the wallet shows blurred behind the password box (nothing behind it can be clicked); unlock to see it.
    return `${walletHead(true)}<div class="lockwrap"><div class="lockback" inert aria-hidden="true">${glanceHtml() || '<div class="glance"><div class="sec"><div class="chainrow glrow"></div><div class="chainrow glrow"></div><div class="chainrow glrow"></div></div></div>'}</div>
      <form class="lockbox" data-unlockform onsubmit="return false"><b>Your wallet is locked</b>
        <input class="field" id="w_unlock" type="password" placeholder="Password" autocomplete="current-password" autofocus><div class="err" id="w_err"></div>
        <button class="btn full" data-act="unlock">Unlock</button>
        <div class="muted">It locks itself after 15 minutes unused.</div>
        <details class="lost"><summary>Lost the password?</summary><div class="muted">Forget the wallet on this computer and type your 12 words again.</div><button type="button" class="btn red" data-act="forget">Forget this wallet</button></details></form></div>`;
  }
  const addrs = walletView.addrs || [];
  if (walletView.tab === 'profile') return profileHtml();
  if (walletView.tab === 'people') return peopleHtml();
  if (walletView.tab === 'messages') return messagesHtml();
  if (walletView.row) {
    const a = rowOf(walletView.row) || {};
    const b = walletView.bal[a.id] || {}, held = holdOf();
    if (held && held.open) return `<span class="back" data-act="hback">← ${esc(a.label || a.name)}</span><div id="w_hold"></div>`;
    return `<span class="back" data-act="back">← All chains</span>
      <div class="sh"><h2>${esc(a.label || a.name)}</h2><span class="pill">${esc(a.unit)}</span></div>
      <div class="bigbal">${b.amount != null ? esc(b.amount) : b.error || !checkable(a) ? '—' : '…'} <small>${esc(a.unit)}</small></div>
      ${b.waiting ? `<div class="muted">+${esc(b.waiting)} ${esc(a.unit)} waiting to confirm: counted once it is in a block</div>` : ''}
      ${!checkable(a) ? '<div class="muted">This chain starts on 1 January 2027. Until then ARCADE is on ARCADE testnet, in your list too.</div>' : `<div class="checked"><span class="muted">${b.busy ? 'Checking on the mesh…' : b.error ? (b.amount != null ? 'Couldn’t check just now: last known shown' : '') : b.at ? 'Checked ' + esc(new Date(b.at * 1000).toLocaleString([], { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })) : ''}</span><button class="btn grey" data-act="refreshone" ${b.busy ? 'disabled' : ''}>↻ Refresh</button></div>`}
      ${b.error ? errBox(b.error) : ''}
      ${payHtml(a)}
      ${checkable(a) ? '<div id="w_hold"></div>' : ''}
      ${a.added ? `<div class="sec"><h4>A wallet you added</h4><div class="muted">Removing it takes its key off this computer. Keep its key or words elsewhere first.</div><button class="btn red" data-act="droprow">Remove this wallet</button></div>` : ''}`;
  }
  const own = shownRows();
  const row = (a) => { const b = walletView.bal[a.id]; return `<div class="chainrow" data-chain-open="${esc(a.id)}">${checkable(a) ? `<button class="rowref${b && b.busy ? ' spin' : ''}" data-act="rowref" data-row="${esc(a.id)}" title="Check this balance now" aria-label="Check ${esc(a.label || a.name)} now">↻</button>` : ''}${coinImg(a.chain)}<span class="nm">${esc(a.label || a.name)}<small class="mono">${esc(a.address.slice(0, 10))}…${esc(a.address.slice(-6))}</small></span><span class="bal ${b && b.error ? 'old' : ''}" ${b && b.error ? `title="${esc(b.error)}"` : ''}>${checkable(a) ? balText(b, a.unit) || '…' : '<small>from Jan 2027</small>'}${b && b.waiting ? `<small>+${esc(b.waiting)} waiting</small>` : ''}</span></div>`; };
  const added = own.filter((a) => a.added);
  return `${walletHead(false)}
    ${startedHtml()}
    ${checkedHtml()}
    ${tagHtml(w, addrs)}
    <div class="sec"><h4>Chains</h4>${own.filter((a) => !a.added).map(row).join('')}
      <label class="muted"><input type="checkbox" id="w_test" ${S.settings.testnets ? 'checked' : ''}> Show test chains</label></div>
    ${added.length ? `<div class="sec"><h4>Wallets you added</h4>${added.map(row).join('')}</div>` : ''}`;
}

// ---------------------------------------------------------------- events from the page side

document.addEventListener('click', async (e) => {
  const el = e.target.closest('[data-cpick],[data-mute],[data-id],[data-x],[data-fav],[data-m],[data-chain],[data-go],[data-act],[data-open],[data-ok],[data-deny],[data-revoke],[data-autooff],[data-chain-open]');
  if (!el) return;
  const d = el.dataset;
  if (d.cpick) { const p = S.picking; S.picking = null; closePop(); if (p && S.tabs.includes(p.t)) { p.t.chain = d.cpick; go(p.url(d.cpick), p.t); render(); } return; }
  if (d.x) { e.stopPropagation(); return closeTab(+d.x); }
  if (d.mute) { e.stopPropagation(); const t = tabById(+d.mute); return t && muteTab(t, false); }
  if (d.id && !d.act) return activate(+d.id);
  if (d.fav) { const f = S.favs[+d.fav]; if (f && isInscribe(f.url)) return openInscribe(); if (f) go(f.url, cur() && !cur().label ? cur() : cur()); return; }
  if (d.m && !el.closest('#mode')) return doMenu(d.m); // (Web2 / Web3 has its own click.)
  if (d.chain) { const t = cur(); if (t) t.chain = d.chain; S.settings.chain = d.chain; saveSettings(); closePop(); render(); $('url').focus(); return; }
  if (d.go === 'web3home') { setMode('web3'); return go(homeUrl()); }
  if (d.go === 'store') { setMode('web3'); return go(W3 + '/_/store'); }
  if (d.go === 'inscribe') return openInscribe();
  if (d.go === 'wallet') return openSide('wallet');
  if (d.open) return go(d.open);
  if (d.act === 'saveopen') {
    const [chain, name] = SAVES[+d.n].site.split('/');
    return newTab(`${W3}${chain === 'insc' ? `/content/${name}` : `/site/${chain}/${name}/`}`, { mode: 'web3' });
  }
  if (d.act === 'saveoff') {
    // (A second press: what is deleted is gone for good.)
    if (!d.sure) { el.dataset.sure = '1'; el.textContent = 'Sure? Press again to delete'; setTimeout(() => { if (el.isConnected) { delete el.dataset.sure; renderSide(); } }, 5000); return; }
    const s = d.n === 'all' ? null : SAVES[+d.n];
    await invoke('saves_forget', { site: s && s.site, key: s && d.k != null ? s.items[+d.k].key : null });
    return loadSaves();
  }
  if (d.revoke) { await invoke('grants_revoke', { origin: d.revoke }); return loadGrants(); }
  if (d.autooff) { await invoke('autopay_off', { origin: d.autooff, chain: d.ac || null }); toast('Auto-approve is off for ' + d.autooff + ': it asks you again'); return loadGrants(); }
  if (d.chainOpen) { walletView.row = d.chainOpen; if (holdOf()) holdOf().open = null; walletView.sendMsg = ''; walletView.pane = walletView.who = null; $('sidebody').scrollTop = 0; renderSide(); loadHold(); return loadBalance(d.chainOpen); }
  if (d.ok || d.deny) return answerSheet(+(d.ok || d.deny), !!d.ok);
  if (d.act) return act(d.act, el);
});

async function answerSheet(id, ok) {
  const a = S.approvals.find((x) => x.id === id);
  if (!a) return;
  if (ok && a.readyAt && Date.now() < a.readyAt) return;
  if (ok && S.wallet.locked) {
    const pw = document.querySelector(`[data-pw="${id}"]`);
    try { await invoke('wallet_unlock', { password: pw ? pw.value : '' }); await refreshWallet(); }
    catch (e) { document.querySelector(`[data-err="${id}"]`).textContent = String(e); sheetKey = ''; drawSheets(); return; }
  }
  await invoke('approve', { id, ok }).catch(() => {});
  S.approvals = S.approvals.filter((x) => x.id !== id);
  render();
}

// A question asked inside the browser (not Windows' own box), at the top of the side panel: resolves true or false.
let askBox = null;
function ask(title, text, ok, danger, no) {
  return new Promise((res) => {
    if (askBox) askBox.res(false);
    askBox = { title, text, ok, danger, res, no };
    renderSide();
    const b = $('sidebody');
    if (b) b.scrollTop = 0;
  });
}
function askHtml() {
  const a = askBox;
  return `<div class="sheet ask"><h3>${esc(a.title)}</h3><div class="asktext">${esc(a.text)}</div>
    <div class="row"><button class="btn grey" data-act="askno">${esc(a.no || 'Cancel')}</button><button class="btn ${a.danger ? 'red' : ''}" data-act="askok">${esc(a.ok)}</button></div></div>`;
}

async function act(what, el) {
  const own = MACTS[what] || IACTS[what] || HACTS[what] || PWACTS[what];
  if (own) { try { return await own(el.dataset, el); } catch (e) { return toast(String(e)); } }
  if (what === 'askok' || what === 'askno') {
    const a = askBox;
    askBox = null;
    renderSide();
    if (a) a.res(what === 'askok');
    return;
  }
  const v = (id) => ($(id) ? $(id).value : '');
  const err = (id, t) => { if ($(id)) $(id).textContent = t; };
  try {
    switch (what) {
      case 'firstshow': (walletView.first = walletView.first || { step: 'see' }).words = await invoke('wallet_pending_words'); return renderSide();
      case 'firsthide': walletView.first.words = null; return renderSide();
      case 'firstwritten': {
        // Four of the twelve, picked at random, to type back from the paper.
        const F1 = walletView.first;
        F1.all = F1.words || await invoke('wallet_pending_words');
        const pick = [];
        while (pick.length < 4) { const i = crypto.getRandomValues(new Uint32Array(1))[0] % 12; if (!pick.includes(i)) pick.push(i); }
        F1.picks = pick.sort((a, b) => a - b);
        F1.step = 'type'; F1.words = null;
        renderSide(); setTimeout(() => $('w_t' + F1.picks[0]) && $('w_t' + F1.picks[0]).focus(), 0); return;
      }
      case 'firstback': walletView.first.step = 'see'; walletView.first.all = null; return renderSide();
      case 'firstimport': walletView.importing = true; return renderSide();
      case 'firstnew': walletView.importing = false; return renderSide();
      case 'startedoff': S.settings.firstrun = false; saveSettings(); return renderSide();
      case 'firstsave': {
        const F1 = walletView.first, ws = F1.all.split(' ');
        const wrong = F1.picks.filter((i) => v('w_t' + i).trim().toLowerCase() !== ws[i]);
        if (wrong.length) return err('w_err', `Word${wrong.length > 1 ? 's' : ''} ${wrong.map((i) => i + 1).join(', ')} ${wrong.length > 1 ? 'don’t' : 'doesn’t'} match your paper.`);
        const words = ws.join(' ');
        if (v('w_pw').length < 8) return err('w_err', 'The password needs 8 or more characters.');
        if (v('w_pw') !== v('w_pw2')) return err('w_err', 'The passwords differ.');
        el.disabled = true;
        try { await invoke('wallet_pending_save', { words, password: v('w_pw') }); }
        catch (e) { el.disabled = false; return err('w_err', String(e).replace(/^./, (c) => c.toUpperCase())); }
        walletView.first = null; walletView.importing = false; walletView.addrs = null; S.pending = null;
        S.settings.firstrun = true; saveSettings();
        toast('Your wallet is saved and backed up. Next: your @name');
        return refreshWallet();
      }
      case 'create': walletView.words = await invoke('wallet_new_words'); walletView.check = null; return renderSide();
      case 'cancelnew': walletView.words = null; walletView.check = null; return renderSide();
      case 'written': {
        // Four of the twelve, picked at random, to type back.
        const pick = [];
        while (pick.length < 4) { const i = crypto.getRandomValues(new Uint32Array(1))[0] % 12; if (!pick.includes(i)) pick.push(i); }
        walletView.check = pick.sort((a, b) => a - b);
        return renderSide();
      }
      case 'showwords': walletView.check = null; return renderSide();
      case 'create2': {
        const ws = walletView.words.split(' ');
        const wrong = walletView.check.filter((i) => v('w_m' + i).trim().toLowerCase() !== ws[i]);
        if (wrong.length) return err('w_err', `Word${wrong.length > 1 ? 's' : ''} ${wrong.map((i) => i + 1).join(', ')} ${wrong.length > 1 ? 'don’t' : 'doesn’t'} match your paper.`);
        if (v('w_pw').length < 8) return err('w_err', 'The password needs 8 or more characters.');
        if (v('w_pw') !== v('w_pw2')) return err('w_err', 'The passwords differ.');
        el.disabled = true;
        await invoke('wallet_import', { words: walletView.words, password: v('w_pw') });
        walletView.words = null;
        walletView.check = null;
        walletView.addrs = null;
        toast('Your wallet is ready');
        await refreshWallet();
        return firstAuto(true);
      }
      case 'import':
        el.disabled = true;
        await invoke('wallet_import', { words: v('w_words'), password: v('w_pw'), standard: $('w_std').checked });
        walletView.addrs = null; walletView.importing = false; walletView.first = null;
        toast('Wallet ready: the same addresses as in Arcade');
        await refreshWallet();
        return firstAuto(true);
      case 'unlock': {
        el.disabled = true;
        const tab = walletView.tab;
        await invoke('wallet_unlock', { password: $('w_unlock') ? v('w_unlock') : '' });
        freshView();
        walletView.tab = tab;
        return refreshWallet();
      }
      case 'vwallet': walletView.tab = 'wallet'; walletView.row = null; $('sidebody').scrollTop = 0; return renderSide();
      case 'vprofile': walletView.tab = 'profile'; $('sidebody').scrollTop = 0; renderSide(); if (walletView.addrs) loadProfile(); return;
      case 'vpeople': walletView.tab = 'people'; walletView.row = null; if (el.dataset.v) F.tab = el.dataset.v; $('sidebody').scrollTop = 0; renderSide(); if (walletView.addrs) loadPeople(); return;
      case 'ftab': F.tab = el.dataset.v; return renderSide();
      case 'fmore': F.more = true; return renderSide();
      case 'fload': F.err = F.sugErr = ''; F.sugAt = 0; renderSide(); return loadPeople();
      case 'follow': case 'unfollow': return followOne(el.dataset.k, what === 'follow');
      case 'person': setMode('web3'); return go(`${W3}/_/address/arctest/${el.dataset.a}`);
      case 'refresh': return checkBalances();
      case 'wkind': if (el.getAttribute('aria-pressed') !== 'true') setKind(el.dataset.kc, el.dataset.k); return;
      case 'rowref': return loadBalance(el.dataset.row, true);
      case 'glref': return glanceCheck(true, el.dataset.row);
      case 'glrefall': return glanceCheck(true);
      case 'refreshone': loadHold(true); return loadBalance(walletView.row);
      case 'hcat': { const h = holdOf(); if (h) { h.tab = el.dataset.k; fillHold(); } return; }
      case 'hmore': { const h = holdOf(); if (h) { h.shown[el.dataset.k] += 30; fillHold(); } return; }
      case 'hopen': { const h = holdOf(), l = h && h[el.dataset.k], i = l && withSending(rowOf(walletView.row), h, el.dataset.k, l).find((x) => idOf(x) === el.dataset.i); if (!i) return; h.open = { k: el.dataset.k, i }; FOUND.g_to = null; $('sidebody').scrollTop = 0; return renderSide(); }
      case 'hback': { const h = holdOf(); if (h) h.open = null; renderSide(); return fillHold(); }
      case 'gall': $('g_amt').value = units(holdOf().open.i.amount, holdOf().open.i.divisibility || 0).replace(/,/g, ''); return;
      case 'give': return giveItem(el);
      case 'topen': { const h = holdOf(), t = h && (h.toks || []).find((x) => x.tick === el.dataset.i); if (!t) return; h.open = { k: 'tok', i: t }; FOUND.g_to = null; renderSide(); return; }
      case 'tsend': return sendTokens();
      case 'tall': { const t = holdOf().open.i; $('g_amt').value = units(free20(t), t.dec == null ? 8 : t.dec).replace(/,/g, ''); return; }
      case 'tpage': setMode('web3'); return go(W3 + el.dataset.u);
      case 'whopick': { const b = el.dataset.b, f = FOUND[b]; if (!f || !f.options) return; FOUND[b] = f.options[+el.dataset.n]; return fillWho(b); }
      case 'hgo': setMode('web3'); return go(W3 + el.dataset.u);
      case 'droprow': {
        const a = rowOf(walletView.row);
        if (!(await ask(`Remove ${a.label}?`, `Its key is taken off this computer. Without its key or words elsewhere, what it holds (${a.address}) can't be spent any more.\n\nIf it is on your card, press Publish on your Profile to take it off there too.`, 'Remove it', true))) return;
        await invoke('wallet_drop', { chain: a.chain, address: a.address });
        walletView.row = null;
        walletView.addrs = await invoke('wallet_addresses');
        return renderSide();
      }
      case 'profload': P.err = ''; renderSide(); return loadProfile();
      case 'publish': return publishProfile();
      case 'picoff': P.pic = null; P.keep = null; P.dirty = true; return renderSide();
      case 'cardhide': case 'cardshow': {
        const r = P.st.rows[+el.dataset.i];
        await invoke('profile_hide', { coin: r.coin, address: r.address, hide: what === 'cardhide' });
        return loadProfile();
      }
      case 'addopen': P.add = {}; return renderSide();
      case 'addclose': P.add = null; return renderSide();
      case 'addgo': return addWallet();
      case 'addpick': return addWallet(el.dataset.pick);
      case 'lock': await invoke('wallet_lock'); freshView(); return refreshWallet();
      case 'forget':
        if (!(await ask('Forget this wallet?', 'It is removed from this computer. You will need your 12 words to use it again. Wallets you added to it go too: keep their keys or words first.', 'Forget it', true))) return;
        await invoke('wallet_forget'); SENDING = []; saveSending(); S.settings.profiled = false; saveSettings(); freshView(); return refreshWallet();
      case 'back': walletView.row = null; return renderSide();
      case 'copy': await navigator.clipboard.writeText($('w_addr').textContent); return toast('Address copied');
      case 'explore': setMode('web3'); return go(`${W3}/_/address/${rowOf(walletView.row).chain}/${$('w_addr').textContent}`);
      case 'tag': {
        walletView.tagMsg = 'Checking…'; walletView.tagTone = 'wait'; renderSide();
        const r = await invoke('wallet_set_tag', { tag: v('w_tag') });
        walletView.tagMsg = r.proven ? '' : (r.why || ''); walletView.tagTone = '';
        return refreshWallet();
      }
      case 'copyarc': await navigator.clipboard.writeText($('w_arcaddr').textContent); return toast('ARCADE address copied');
      case 'tagcheck': {
        walletView.tagMsg = 'Asking the mesh…'; walletView.tagTone = 'wait'; renderSide();
        const r = await invoke('wallet_tag_check', { tag: v('w_tag'), chain: 'arctest' });
        walletView.tagMsg = r.state === 'free' ? `@${r.tag} is free on ARCADE: you can claim it.` : r.state === 'yours' ? `@${r.tag} is already yours: press "I already own this name".` : `@${r.tag} is taken on ARCADE.`;
        // Green when it can be had (free, or already this wallet's), red when someone else holds it.
        walletView.tagTone = r.state === 'taken' ? '' : 'good';
        loadBalance('arctest', true);
        return renderSide();
      }
      case 'firstarc': {
        FIRST.state = 'asked'; FIRST.msg = ''; FIRST.txid = ''; FIRST.since = Date.now(); renderSide();
        return firstAsk();
      }
      case 'tagclaim': {
        const tag = v('w_tag').trim().replace(/^@/, '').toLowerCase();
        if (!tag) { walletView.tagMsg = 'Type the @name to claim.'; return renderSide(); }
        // The claim is paid in ARCADE: wait for the first ARCADE rather than fail on an empty address.
        if (!hasArcade()) {
          walletView.tagTone = 'wait';
          walletView.tagMsg = FIRST.state === 'asked' || FIRST.state === 'sending' ? 'Waiting for your first ARCADE to arrive: claim it then.' : 'The claim is paid in ARCADE: your first ARCADE is asked for when the wallet is saved, or send a little to your ARCADE address.';
          return renderSide();
        }
        if (!(await ask(`Claim @${tag} on ARCADE?`, 'This sends a small transaction from your ARCADE address carrying the claim, as Arcade does. Only the network fee is spent.', `Claim @${tag}`))) return;
        el.disabled = true;
        walletView.tagMsg = 'Checking it is free, then sending…'; walletView.tagTone = 'wait'; renderSide();
        const r = await invoke('wallet_claim_tag', { tag, chain: 'arctest' });
        walletView.tagTone = 'good';
        walletView.tagMsg = r.already ? `@${tag} is already yours.` : `Claim sent (${String(r.txid || '').slice(0, 12)}…). It's proven once it's in a block: usually within a few minutes.`;
        toast(`Claim for @${tag} sent`);
        return refreshWallet();
      }
      case 'pane': { const p = el.dataset.p; walletView.pane = walletView.pane === p ? null : p; walletView.who = null; walletView.sendMsg = ''; renderSide(); if (walletView.pane === 'send' && $('s_to')) $('s_to').focus(); return; }
      case 'scanqr': return window.scanQr && window.scanQr(el.dataset.for, el.dataset.amt || '');
      case 'sppick': { const id = el.dataset.coin; SPLIT.picks = el.checked ? [...SPLIT.picks.filter((x) => x !== id), id].slice(0, 20) : SPLIT.picks.filter((x) => x !== id); return planSplit(); }
      case 'split': {
        const a = rowOf(walletView.row), pl = SPLIT.plan;
        if (!pl || !SPLIT.picks.length) return;
        if (!(await ask(`Split ${pl.amount} ${a.unit} into ${pl.n} coins?`, `${pl.inputs > 1 ? `${pl.inputs} coins joined, then ` : ''}${pl.n} coins of about ${pl.each_amount} ${a.unit} each, all to your own address. The network fee, ${pl.fee_amount} ${a.unit}, comes out of ${pl.inputs > 1 ? 'them' : 'the coin'}.`, 'Split'))) return;
        SPLIT.busy = true; renderSide();
        let r;
        try { r = await invoke('wallet_split', { chain: a.chain, coins: SPLIT.picks, n: pl.n, go: true }); }
        catch (e) { SPLIT.busy = false; SPLIT.err = String(e); return renderSide(); }
        SPLIT.busy = false;
        Object.assign(SPLIT, { chain: null, coins: null, picks: [], plan: null });
        walletView.pane = null;
        renderSide();
        toast(`Split into ${r.n} coins · ${String(r.txid).slice(0, 12)}… They can be spent once it's in a block.`, 7000);
        return loadBalance(a.id);
      }
      case 'send': {
        const a = rowOf(walletView.row), to = v('s_to').trim(), amt = v('s_amt').trim();
        if (!to || !amt) return err('s_err', 'Fill in who and how much.');
        if (!(+amt > 0)) return err('s_err', 'The amount needs to be a number, such as 5 or 0.25.');
        el.disabled = true;
        err('s_err', /^@|\./.test(to) ? 'Looking up the name…' : '');
        const view = walletView, who = await payee('s_to', a);
        if (view !== walletView || view.row !== a.id) return;
        // Built and checked first, not sent: the sheet shows the real fee and total (security review AB-01).
        const allKinds = !!($('s_all') && $('s_all').checked);
        err('s_err', 'Working out the fee…');
        let q;
        try { q = await invoke('wallet_send', { chain: a.chain, to: who.address, amount: amt, from: a.address, every: allKinds, maxFee: null }); }
        catch (e) { el.disabled = false; return err('s_err', String(e)); }
        if (view !== walletView || view.row !== a.id) return;
        err('s_err', '');
        el.disabled = false;
        const checked = q.checked > 1 ? `Your coins were checked by ${q.checked} arcades.` : q.checked === 1 ? 'Your coins were checked by 1 arcade (no other one answered).' : '';
        if (!(await ask(`Send ${amt} ${a.unit}?`, `${who.text}\n\nNetwork fee: ${q.fee_amount} ${a.unit}\nTotal: ${q.total} ${a.unit}${checked ? `\n\n${checked}` : ''}\n\nThis can't be undone.`, 'Send'))) return;
        const again = document.querySelector('#sidebody [data-act="send"]');
        if (again) again.disabled = true;
        let r;
        try { r = await invoke('wallet_send', { chain: a.chain, to: who.address, amount: amt, from: a.address, every: allKinds, maxFee: q.fee }); }
        finally { if (again) again.disabled = false; }
        walletView.sendMsg = '';
        walletView.pane = walletView.who = null;
        renderSide();
        toast(`Sent · fee ${r.fee_amount || ''} ${a.unit} · ${String(r.txid).slice(0, 12)}…`, 6000);
        delete ADDR_KINDS.got[a.chain];
        return loadBalance(a.id);
      }
      case 'peers': {
        const peers = v('peers').split('\n').map((x) => x.trim()).filter(Boolean).slice(0, 20);
        await invoke('mesh_set_peers', { peers });
        S.settings.peers = peers; // kept in step, so the frame's next settings save doesn't put the old list back
        return toast('Reconnecting…');
      }
      case 'updcheck': return loadUpdate(true);
      case 'updnow': return updateNow();
      case 'aidstart': {
        AID.busy = true; AID.msg = ''; renderSide();
        try { AID.code = await invoke('arcade_id_start', { node: v('aid_node').trim() || null }); aidWait(); } catch (e) { AID.msg = String(e); }
        AID.busy = false;
        return renderSide();
      }
      case 'aidcopy': await navigator.clipboard.writeText(AID.code ? AID.code.code : ''); return toast('Code copied: paste it in the Arcade app');
      case 'aidcancel': clearInterval(AID.timer); AID.code = null; await invoke('arcade_id_cancel'); return renderSide();
      case 'aidprove': return aidProve();
      case 'aidout': {
        if (!(await ask('Log out of ARCADE ID?', 'The browser forgets the pairing and the proof the Arcade app signed. To stop the app taking requests from it, unpair it in the Arcade app too.', 'Log out'))) return;
        AID.st = null; await invoke('arcade_id_forget'); AID.msg = 'Logged out.'; return aidLoad();
      }
      case 'freezelog': {
        const t = await invoke('freeze_log_read'), box = document.getElementById('freezelog_text');
        box.textContent = t || 'No freeze has been logged.'; box.hidden = false; return;
      }
      case 'devarcade': {
        const at = v('dev_arcade').trim();
        await invoke('mesh_set_dev', { at });
        S.settings.dev_arcade = at || null; // kept in step, as peers
        return toast(at ? `From the next start the browser links to ${at} only. Close and open the browser to use it.` : 'From the next start the browser uses the mesh as usual.', 7000);
      }
      case 'look': return setLook({ id: el.dataset.id || null });
      case 'lookoff': return setLook({ id: el.dataset.id, forget: true });
      case 'themes': return newTab(W3 + '/_/store?cat=themes', { mode: 'web3' });
    }
  } catch (e) {
    el && (el.disabled = false);
    if (what.startsWith('tag')) { walletView.tagMsg = String(e); walletView.tagTone = ''; return renderSide(); }
    const box = document.querySelector('#sidebody .err');
    if (box) box.textContent = String(e); else toast(String(e));
  }
}

document.addEventListener('change', (e) => {
  if (e.target.id === 's_local') {
    S.settings.use_local = e.target.checked;
    saveSettings();
    invoke('mesh_set_local', { on: e.target.checked }).then(() => toast(e.target.checked ? 'Now using the Arcade on this computer first. Reconnecting…' : 'Now using arcades on the internet only. Reconnecting…', 5000)).catch((err) => toast(String(err)));
    return;
  }
  if (e.target.id === 's_back') {
    const on = e.target.checked;
    invoke('background_set', { on }).then(() => { S.settings.background = on; saveSettings(); toast(on ? 'Closing the window now keeps the browser running, with an icon by the clock' : 'Closing the window now ends the browser', 5000); render(); })
      .catch((err) => { e.target.checked = false; toast(String(err), 6000); });
    return;
  }
  if (e.target.id === 's_lock') { S.settings.lock_min = +e.target.value; saveSettings(); sendLockAfter(); toast(`The wallet locks after ${e.target.value} minutes unused`); return; }
  if (e.target.id === 's_every') { S.settings.check_min = +e.target.value; saveSettings(); toast(`Balances are checked every ${e.target.value} minute${e.target.value === '1' ? '' : 's'}`); return; }
  if (e.target.id === 's_pwoff') { S.settings.pw_off = !e.target.checked; saveSettings(); toast(e.target.checked ? 'The browser offers to keep your website logins' : 'The browser won’t offer to keep logins. Saved ones are still filled in'); return; }
  if (e.target.id === 's_autopay') { S.settings.autopay_off = !e.target.checked; saveSettings(); toast(e.target.checked ? 'Sites you allow can take small payments by themselves' : 'Auto-approve is off: every payment is asked'); return renderSide(); }
  if (e.target.id === 's_freezelog') { S.settings.freeze_log = e.target.checked; saveSettings(); toast(e.target.checked ? 'The freeze log starts when the browser starts again' : 'The freeze log stops when the browser starts again'); return; }
  if (e.target.id === 's_saves') { S.settings.saves = e.target.checked; saveSettings(); toast(e.target.checked ? 'Games and sites on chain can save here. Reload one that is open' : 'Saving is off. What is saved stays until you delete it'); return; }
  if (e.target.id === 's_autoup') { S.settings.auto_update = e.target.checked; if (UPD.st) UPD.st.auto = e.target.checked; saveSettings(); return; }
  if (e.target.id === 's_relay' || e.target.id === 's_relay_data' || e.target.id === 's_relay_router') {
    const on = e.target.checked, id = e.target.id, req = id === 's_relay' ? { on } : id === 's_relay_router' ? { router: on } : { unlimited: on };
    invoke('relay_set', req).then((r) => { RELAY = r; renderSide(); toast(id === 's_relay' ? (on ? 'Relaying for other browsers' : 'Relay off') : id === 's_relay_router' ? (on ? 'Opening the port on your router…' : 'The browser won\u2019t open your router\u2019s port (any it opened is closed)') : (on ? 'Relaying on mobile data too' : 'Relaying on Wi-Fi only')); setTimeout(loadRelay, 6000); })
      .catch((err) => { e.target.checked = !on; toast(String(err), 6000); });
    return;
  }
  if (e.target.id === 's_welcome') { S.settings.welcome = e.target.checked; saveSettings(); return; }
  if (e.target.id === 'w_test') { S.settings.testnets = e.target.checked; saveSettings(); renderSide(); checkBalances(); }
  if (e.target.dataset.file === 'picture' && e.target.files[0]) {
    readPicture(e.target.files[0]).then((p) => { P.pic = p; P.dirty = true; P.msg = ''; renderSide(); }).catch((err) => { P.msg = err.message; P.tone = ''; renderSide(); });
  }
});

// The Web3 cache (w3cache.rs): on-chain pages kept on this computer so they open at once next time.
let CACHE = null;
const mbText = (mb) => (mb >= 1024 ? mb / 1024 + ' GB' : mb + ' MB');
function cacheHtml(fresh) {
  // (Read again each time Settings is drawn: what it holds grows as pages are opened.)
  if (!fresh) invoke('cache_state').then((c) => { CACHE = c; const el = $('cachesec'); if (el) el.innerHTML = cacheHtml(true); }).catch(() => {});
  if (!CACHE) return '<h4>Web3 cache</h4><div class="muted">Reading…</div>';
  const used = CACHE.used / 1048576, pct = Math.min(100, (100 * used) / CACHE.mb);
  return `<h4>Web3 cache</h4><div class="muted">On-chain pages and files you open are kept here, so they open at once next time. A name's site is still checked on the mesh each time: if it has changed you'll see <b>↻ Newer version</b> beside the address. Private tabs keep nothing.</div>
    <div class="cachebar"><i style="width:${pct.toFixed(1)}%"></i></div>
    <div class="muted">${used < 10 ? used.toFixed(1) : Math.round(used)} MB of ${mbText(CACHE.mb)} used, ${CACHE.files.toLocaleString()} file${CACHE.files === 1 ? '' : 's'}</div>
    <label class="muted">Keep up to <select class="field inl" id="s_cache">${CACHE.choices.map((m) => `<option value="${m}"${m === CACHE.mb ? ' selected' : ''}>${mbText(m)}</option>`).join('')}</select></label>
    <button class="btn grey" id="cacheclear">Empty the cache</button>`;
}
document.addEventListener('click', (e) => {
  if (e.target.id !== 'cacheclear') return;
  invoke('cache_clear').then((c) => { CACHE = c; $('cachesec').innerHTML = cacheHtml(true); toast('The Web3 cache is empty'); }).catch((err) => toast(String(err)));
});
document.addEventListener('change', (e) => {
  if (e.target.id !== 's_cache') return;
  const mb = +e.target.value;
  S.settings.cache_mb = mb;
  saveSettings();
  invoke('cache_set', { mb }).then((c) => { CACHE = c; $('cachesec').innerHTML = cacheHtml(true); toast(`The Web3 cache keeps up to ${mbText(mb)}`); }).catch((err) => toast(String(err)));
});

function saveSettings() { invoke('store_put', { name: 'settings', value: Object.assign({}, S.settings) }).then(() => tellFrames('settings')).catch(() => {}); }
listen('frames-store', async ({ payload: p }) => {
  if (!p || (ME && p.from === ME.label) || !['settings', 'favourites', 'history'].includes(p.name)) return;
  const v = await invoke('store_get', { name: p.name }).catch(() => null);
  if (p.name === 'settings' && v && typeof v === 'object') { S.settings = v; sendLockAfter(); }
  if (p.name === 'favourites' && Array.isArray(v)) S.favs = v;
  if (p.name === 'history' && Array.isArray(v)) S.history = v;
  render();
  if (S.side) renderSide();
});
listen('frames-look', async ({ payload: p }) => { if (!p || (ME && p.from === ME.label)) return; try { wearLook(await invoke('theme_state')); } catch (e) {} });

// ---------------------------------------------------------------- toolbar

$('newtab').onclick = () => newTab();
$('back').onclick = () => tabAct('back');
$('fwd').onclick = () => tabAct('forward');
$('reload').onclick = () => { const t = cur(); tabAct(t && t.loading ? 'stop' : 'reload'); };
$('home').onclick = () => { const t = cur(); if (t && t.mode === 'web3') go(homeUrl()); else go(HOME); };
$('star').onclick = toggleFav;
$('walletbtn').onclick = () => openSide('wallet');
$('meshdot').onclick = () => openSide('settings');
// (Clicking the button of an open menu closes it: the menu's layer loses the focus first, so it is already closed.)
const justClosed = (id) => S.popWas === id && Date.now() - (S.popClosedAt || 0) < 400;
// The window's own buttons, in the tab strip (the window has no title bar of its own).
{
  const win = window.__TAURI__.window.getCurrentWindow();
  $('wmin').onclick = () => win.minimize();
  $('wmax').onclick = () => win.toggleMaximize();
  $('wclose').onclick = () => win.close();
  const maxIcon = async () => { const m = await win.isMaximized(); $('wmax').innerHTML = m ? '&#xE923;' : '&#xE922;'; $('wmax').title = m ? 'Restore' : 'Maximise'; };
  win.onResized(() => maxIcon());
  maxIcon();
  // Moving the window by the tab line's empty space: the system's own move (win_drag), started while the button is
  // held. It goes as far as the pointer goes, to any screen, snaps to the sides and the top (Windows, and Linux
  // desktops that snap), and a maximised window dragged comes back to its own size. A double click maximises.
  const empty = (t) => t.id === 'strip' || t.id === 'logo' || t.id === 'dragspace' || t.id === 'tabs' || t.id === 'winctl';
  const strip = $('strip');
  strip.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || e.pointerType === 'touch' || !empty(e.target)) return;
    e.preventDefault();
    if (e.detail === 2) return win.toggleMaximize();
    invoke('win_drag').catch(() => {});
  });
  // A tab dragged down out of the tab line (or out of the window) opens in a window of its own, which then follows
  // the pointer until the button is let go; its page moves as it is, nothing reloads. The only tab of a window moves
  // the window instead.
  let held = null;
  const tabsEl = $('tabs');
  tabsEl.addEventListener('pointerdown', (e) => {
    const el = e.target.closest('.tab');
    if (e.button !== 0 || e.pointerType === 'touch' || !el || e.target.closest('.x')) return;
    held = { el, id: +el.dataset.id, x: e.clientX, y: e.clientY, pid: e.pointerId, moved: false };
    try { el.setPointerCapture(e.pointerId); } catch (err) {}
  });
  const letGo = () => { if (held) { held.el.classList.remove('dragging'); try { held.el.releasePointerCapture(held.pid); } catch (err) {} } held = null; };
  tabsEl.addEventListener('pointermove', (e) => {
    if (!held) return;
    if (!(e.buttons & 1)) return letGo();
    const dx = e.clientX - held.x, dy = e.clientY - held.y;
    if (!held.moved && Math.hypot(dx, dy) < 6) return;
    held.moved = true;
    held.el.classList.add('dragging');
    const t = S.tabs.find((x) => x.id === held.id);
    if (!t) return letGo();
    // (Let go over another window's tab line, it joins that window: tab-dropped.)
    if (S.tabs.length === 1) { letGo(); return invoke('win_drag', t.label ? { tab: t.label, info: tabInfo(t) } : {}).catch(() => {}); }
    const r = strip.getBoundingClientRect();
    const out = e.clientY > r.bottom + 36 || e.clientY < -8 || e.clientX < -8 || e.clientX > window.innerWidth + 8;
    if (out) { letGo(); detach(t); }
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) tabsEl.addEventListener(ev, () => { if (held && held.moved) S.tabDragAt = Date.now(); letGo(); });
  window.addEventListener('blur', letGo);
}
$('sideclose').onclick = () => { if (askBox) { askBox.res(false); askBox = null; } S.side = null; render(); };
$('menubtn').onclick = () => (S.pop === 'menu' ? closePop() : justClosed('menu') ? null : menu());
$('chainbtn').onclick = () => (S.pop === 'chains' ? closePop() : justClosed('chains') ? null : chainMenu());
document.querySelectorAll('#mode button').forEach((b) => (b.onclick = () => { setMode(b.dataset.m); $('url').focus(); $('url').select(); }));
$('addr').onsubmit = (e) => {
  e.preventDefault();
  const t = cur();
  const v = $('url').value;
  const u = resolve(t && t.mode === 'web3' ? web3Typed(v) : v, t ? t.mode : 'web2', t ? t.chain : 'doge');
  if (u) { go(u); $('url').blur(); }
};
$('url').onfocus = () => setTimeout(() => $('url').select(), 0);
$('url').addEventListener('input', () => w3pre());
$('url').addEventListener('blur', () => setTimeout(w3pre, 0));
$('startform').onsubmit = (e) => {
  e.preventDefault();
  const t = cur();
  const u = resolve($('startq').value, t ? t.mode : 'web2', t ? t.chain : 'doge');
  $('startq').value = '';
  if (u) go(u);
};
$('findq').onkeydown = (e) => { if (e.key === 'Enter') find(e.shiftKey); if (e.key === 'Escape') $('findclose').click(); };
$('findnext').onclick = () => find(false);
$('findprev').onclick = () => find(true);
$('findclose').onclick = () => { $('findbar').hidden = true; S.find = false; };
$('strip').addEventListener('contextmenu', (e) => {
  if (e.target.closest('#winctl,#newtab')) return;
  e.preventDefault();
  const el = e.target.closest('.tab');
  tabMenu(el ? +el.dataset.id : null, e.clientX, e.clientY);
});
if ($('splitbar')) {
  // Split view's divider: drag to size the two pages (not on the phone, which has no split view).
  const bar = $('splitbar');
  let held = null, sent = 0;
  const send = () => { sent = Date.now(); if (held) invoke('tab_ratio', { ratio: held.ratio || 0.5 }).catch(() => {}); };
  bar.addEventListener('pointerdown', (e) => {
    const t = cur(), o = partner(t);
    if (!o || e.button !== 0) return;
    e.preventDefault();
    held = t.side === 'l' ? t : o;
    try { bar.setPointerCapture(e.pointerId); } catch (err) {}
  });
  bar.addEventListener('pointermove', (e) => {
    if (!held) return;
    const area = Math.max(120, window.innerWidth - ((S.lay && S.lay.right) || 0));
    held.ratio = Math.min(0.8, Math.max(0.2, e.clientX / area));
    layout();
    if (Date.now() - sent > 30) send();
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) bar.addEventListener(ev, () => { if (held) { send(); held = null; saveSession(); } });
}
if ($('devbar')) {
  // Developer tools' bar: drag to size, Pop out, ✕ (not on the phone).
  const b = $('devbar');
  let held = null;
  b.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || e.target.closest('button')) return;
    e.preventDefault();
    held = true;
    try { b.setPointerCapture(e.pointerId); } catch (err) {}
  });
  b.addEventListener('pointermove', (e) => {
    if (!held) return;
    S.devH = window.innerHeight - e.clientY - DEVBAR;
    layout();
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) b.addEventListener(ev, () => { held = null; });
  b.addEventListener('click', (e) => {
    const x = e.target.closest('[data-dev]'), t = cur();
    if (x && t && t.label) invoke('devtools_dock', { tab: t.label, what: x.dataset.dev }).catch((err) => toast(String(err)));
  });
}
$('tabs').addEventListener('auxclick', (e) => { const el = e.target.closest('[data-id]'); if (el && e.button === 1) closeTab(+el.dataset.id); });

document.addEventListener('keydown', (e) => {
  const k = e.key.toLowerCase();
  const c = e.ctrlKey || e.metaKey;
  if (e.key === 'Enter' && e.target.id === 'pw_gate') { e.preventDefault(); return PWACTS.pwgate(); }
  if (c && e.shiftKey && k === 'n') { e.preventDefault(); return newTab(null, { priv: true }); }
  if (c && e.shiftKey && k === 'b') { e.preventDefault(); return doMenu('favbar'); }
  if (c && e.shiftKey && k === 't') { e.preventDefault(); return reopenTab(); }
  if (c && k === 't') { e.preventDefault(); return newTab(); }
  if (c && k === 'w') { e.preventDefault(); return S.active && closeTab(S.active); }
  if (c && k === 'l') { e.preventDefault(); $('url').focus(); return $('url').select(); }
  if (c && k === 'd') { e.preventDefault(); return toggleFav(); }
  if (c && k === 's') { e.preventDefault(); return doMenu('save'); }
  if (c && k === 'o') { e.preventDefault(); return doMenu('open'); }
  if (c && k === 'p') { e.preventDefault(); return tabAct('print'); }
  if (c && k === 'f') { e.preventDefault(); return openFind(); }
  if (c && k === 'h') { e.preventDefault(); return openSide('history'); }
  if (c && k === 'j') { e.preventDefault(); return openSide('downloads'); }
  if (c && (k === '=' || k === '+')) { e.preventDefault(); return zoom(0.1); }
  if (c && k === '-') { e.preventDefault(); return zoom(-0.1); }
  if (c && k === '0') { e.preventDefault(); return zoom(0); }
  if (c && k === 'tab') { e.preventDefault(); const i = S.tabs.findIndex((t) => t.id === S.active); const n = S.tabs[(i + (e.shiftKey ? -1 : 1) + S.tabs.length) % S.tabs.length]; return n && activate(n.id); }
  if (k === 'f5' || (c && k === 'r')) { e.preventDefault(); return tabAct('reload'); }
  if (k === 'f12') { e.preventDefault(); return tabAct('devtools'); }
  if (k === 'f11') { e.preventDefault(); return setFull(S.full ? null : 'f11'); }
  if (k === 'f10') { e.preventDefault(); return reveal(); }
  if (e.altKey && k === 'arrowleft') return tabAct('back');
  if (e.altKey && k === 'arrowright') return tabAct('forward');
  if (k === 'escape') closePop();
});

// ---------------------------------------------------------------- from Rust

// A page shown at once from the Web3 cache has a newer version on the mesh (w3cache.rs): offered beside the address.
listen('w3-newer', ({ payload: p }) => {
  const t = S.tabs.find((x) => x.label === p.tab);
  if (!t || t.newer) return;
  t.newer = true;
  render();
});
if ($('newer')) $('newer').onclick = () => { const t = cur(); if (t) { t.newer = false; tabAct('reload'); render(); } };
listen('tab-load', ({ payload: p }) => {
  const t = S.tabs.find((x) => x.label === p.tab);
  if (!t) return;
  t.url = p.url;
  t.loading = p.loading;
  followChain(t);
  // Another page: never keep the last one's name and icon.
  if (pageOf(p.url) !== t.page) { t.page = pageOf(p.url); t.title = siteName(p.url); t.icon = ''; }
  if (p.loading) t.newer = false;
  // The tab follows where it went: a link out of Web3 to a website is Web2, and back.
  if (t.url.startsWith(W3) && !isWelcome(t.url)) t.mode = 'web3';
  else if (/^(https?|file):/i.test(t.url) && !t.url.startsWith(W3)) t.mode = 'web2';
  if (!p.loading) { remember(t); saveSession(); }
  render();
});
// The icon a page is shown with, as the engine drew it (Android): the picture of every favourite of that site.
function host(u) { try { return new URL(u).hostname.replace(/^(www|m)\./, ''); } catch (e) { return ''; } }
listen('tab-icon', ({ payload: p }) => {
  if (!/^data:image\/png;base64,/.test(p.pic || '') || !/^https:/.test(p.url || '')) return;
  const t = S.tabs.find((x) => x.label === p.tab);
  if (t) t.pic = { of: host(p.url), src: p.pic }; // (For a favourite made of it later.)
  let n = 0;
  for (const f of S.favs) if (!f.pic && /^https:/.test(f.url) && host(f.url) === host(p.url)) { f.pic = p.pic; n++; }
  if (n) { saveFavs(); render(); }
});
listen('tab-meta', ({ payload: p }) => {
  const t = S.tabs.find((x) => x.label === p.tab);
  if (!t) return;
  // Late news of a page the tab has left.
  if (t.page && p.url && pageOf(p.url) !== t.page && t.loading) return;
  // With no title of its own WebView2 gives the page's address: the site's name reads better.
  const bare = (s) => s.replace(/^[a-z]+:\/\//i, '').replace(/\/$/, '');
  t.title = p.title && bare(p.url || t.url) !== bare(p.title) ? p.title : siteName(t.url);
  t.icon = p.icon || '';
  if (S.history[0] && S.history[0].url === t.url) S.history[0].title = t.title;
  const f = S.favs.find((f) => sameFav(f.url, t.url)), own = ownIcon(t);
  if (f && own && f.icon !== own && own.length < 2000) { f.icon = own; saveFavs(); favIcons(); }
  render();
});
// Whether this is the default browser: looked at when the settings open and when the window is come back to.
// ---------------------------------------------------------------- relay (relay.rs)

let RELAY = null;
async function loadRelay() {
  try { RELAY = await invoke('relay_state'); } catch (e) { RELAY = { err: String(e) }; }
  if (S.side === 'settings') renderSide();
}
setInterval(() => { if (S.side === 'settings' && !document.hidden) loadRelay(); }, 10000);

// The relay is off until the user says yes. A computer asks once, when its wallet is saved and its @name claimed:
// yes turns it on (Windows then asks to let the browser through its firewall, and the router can be asked to open
// the port); no leaves it off, and Settings › Relay can turn it on later.
async function relayOffer() {
  if (window.PHONE || S.settings.relayAsked || relayOffer.busy || askBox || S.approvals.length || document.hidden) return;
  if (!S.wallet.exists || !(S.wallet.tag || S.mesh.handle)) return;
  relayOffer.busy = true;
  try {
    const r = await invoke('relay_state').catch(() => null);
    if (!r || r.on) { S.settings.relayAsked = true; saveSettings(); return; }
    if (!S.side) { S.side = 'settings'; render(); }
    const yes = await ask('Help the network: be a relay?',
      'Your browser can pass other people\'s encrypted Arcade links on to arcades, for those who can\'t reach one themselves. It can\'t read them, and it only passes them to arcades with a registered @name.\n\n' +
      'While it is on, your internet address and the relay\'s port are listed to other browsers so they can reach you, and it uses some of your upload.\n\n' +
      'If you say yes, two things may pop up or happen:\n' +
      '1. Windows asks to let Arcade Browser through its firewall, so other browsers can talk to it: choose Allow.\n' +
      '2. If you choose it next, the browser asks your home router to open the one port arcades and browsers use to reach it (a small router rule, UPnP, removed when the relay is off).\n\n' +
      'You can change this any time in Settings › Relay.', 'Yes, be a relay', false, 'No thanks');
    S.settings.relayAsked = true;
    saveSettings();
    if (!yes) { toast('Relay left off. Settings › Relay can turn it on.'); return; }
    const router = await ask('Open the port on your router too?',
      'Optional. Without it, the relay still works for browsers that can reach you (on your home network, or if your router lets them in). With it, the browser asks your router (UPnP) to forward its one port to this computer, for as long as the relay is on.',
      'Yes, open the port', false, 'No, skip this');
    RELAY = await invoke('relay_set', { on: true, router });
    toast(router ? 'Relaying for other browsers. Allow Arcade Browser through the Windows firewall if asked.' : 'Relaying for other browsers, without opening the router port. Allow Arcade Browser through the Windows firewall if asked.');
    renderSide();
  } catch (e) { toast(String(e)); }
  finally { relayOffer.busy = false; }
}
setInterval(relayOffer, 8000);
const bytesTxt = (n) => (n >= 1e9 ? (n / 1e9).toFixed(2) + ' GB' : n >= 1e6 ? (n / 1e6).toFixed(1) + ' MB' : n >= 1e3 ? Math.round(n / 1e3) + ' kB' : (n || 0) + ' bytes');
function relayHtml() {
  const r = RELAY;
  if (!r) return '<div class="sec"><h4>Relay</h4><div class="muted">Reading…</div></div>';
  if (r.err) return `<div class="sec"><h4>Relay</h4><div class="err">${esc(r.err)}</div></div>`;
  const say = {
    off: 'Off: this browser passes nothing on.',
    'mobile data': 'Waiting for Wi-Fi: on mobile data it relays only when you have unlimited data (below).',
    'no port': `It couldn't open a port to listen on (${'8471–8479'} are all in use).`,
    checking: 'On. Asking an arcade to check that other browsers can reach this one…',
    'no checker': 'On, but none of the arcades this browser is linked to can check relays yet: they need the Arcade release with browser relays (it isn\u2019t out yet). It asks again every few minutes.',
    reachable: `On, and other browsers can reach this one (port ${r.port}).`,
    blocked: `On, but other browsers can't reach this one: ${r.why || 'a router or firewall blocks incoming links'}. Opening port ${r.port} (TCP) on your router lets it relay.`,
  }[r.status] || '';
  // The router (UPnP): what happened when the browser asked it to open the port.
  const routerSay = !r.on || !r.router ? '' : {
    trying: `Asking your router to open port ${r.port}…`,
    opened: `Your router opened port ${r.port} for this browser (UPnP). It's closed again when you turn the relay off.`,
    shared: `Your router opened port ${r.port}, but your internet provider shares one address between homes, so others still can't reach this browser. Nothing at home can change that.`,
    none: `No router answered (UPnP may be off on it): open port ${r.port} (TCP) on your router by hand to relay.`,
    refused: `Your router didn't open the port${r.router_why ? ` (${r.router_why})` : ''}: open port ${r.port} (TCP) on it by hand to relay.`,
    'not needed': `Port ${r.port} is already open on your router, so the browser leaves it as it is.`,
  }[r.router_status] || '';
  const n = (x) => Number(x || 0).toLocaleString();
  return `<div class="sec"><h4>Relay</h4>
    <div class="muted">Pass other people's links to the mesh on through this browser, so the network gets faster and reaches further as more people use it. Everything stays encrypted between them and the arcade: this browser can't read it. It only passes links to arcades with a registered @name.</div>
    <label class="muted"><input type="checkbox" id="s_relay" ${r.on ? 'checked' : ''}> Relay for other browsers${r.phone ? '' : ' (on by default on a computer)'}</label>
    ${r.phone ? `<label class="muted"><input type="checkbox" id="s_relay_data" ${r.unlimited ? 'checked' : ''} ${r.on ? '' : 'disabled'}> I have unlimited mobile data: relay on mobile data too (otherwise on Wi-Fi only)</label>` : ''}
    ${r.on ? `<label class="muted"><input type="checkbox" id="s_relay_router" ${r.router ? 'checked' : ''}> Open the port on my router automatically (UPnP)</label>` : ''}
    <div class="${r.status === 'blocked' ? 'err' : 'muted'}" style="margin-top:6px">${esc(say)}</div>
    ${routerSay ? `<div class="${r.router_status === 'refused' || r.router_status === 'none' || r.router_status === 'shared' ? 'err' : 'muted'}" style="margin-top:4px">${esc(routerSay)}</div>` : ''}
    <table class="relayt"><tr><th></th><th>Today</th><th>In all</th></tr>
      <tr><td>Questions relayed for others</td><td>${n(r.today.questions)}</td><td>${n(r.total.questions)}</td></tr>
      <tr><td>Browsers helped</td><td>${n(r.today.browsers)}</td><td>${n(r.total.browsers)}</td></tr>
      <tr><td>Data passed on</td><td>${bytesTxt(r.today.bytes)}</td><td>${bytesTxt(r.total.bytes)}</td></tr></table>
    <div class="muted">${r.now ? `Passing ${r.now} link${r.now === 1 ? '' : 's'} now. ` : ''}${r.used ? `This browser has linked through another's relay ${n(r.used)} time${r.used === 1 ? '' : 's'}. ` : ''}${r.relays_known ? `${r.relays_known} relay${r.relays_known === 1 ? '' : 's'} known, for when no arcade can be reached directly.` : ''}</div></div>`;
}

async function readDefault() {
  const is = await invoke('default_browser', { ask: false }).catch(() => false);
  if (is !== S.isDefault) { S.isDefault = is; if (S.side === 'settings') renderSide(); }
}
const setDefault = () => invoke('default_browser', { ask: true }).then(() => setTimeout(readDefault, 1500)).catch((e) => toast(String(e), 6000));
window.addEventListener('focus', () => { if (S.side === 'settings') readDefault(); });
listen('open-tab', ({ payload: p }) => newTab(p.url, { priv: !!p.private }));
// Shortcuts pressed while a page had the keyboard.
listen('key', ({ payload: p }) => {
  const k = p.key;
  // A click on the page: an open menu or the address bar's suggestions close.
  if (k === 'pointer') { if (S.reveal) reveal(); if (S.pop) closePop(); else hideLayer(); return; }
  if (k === 'f11') return setFull(S.full ? null : 'f11');
  if (k === 'f10') return reveal();
  if (k === 'ctrl+shift+t') return reopenTab();
  if (k === 'ctrl+t') return newTab();
  if (k === 'ctrl+w') return S.active && closeTab(S.active);
  if (k === 'ctrl+l' || k === 'f6') { $('url').focus(); return $('url').select(); }
  if (k === 'ctrl+d') return toggleFav();
  if (k === 'ctrl+s') return doMenu('save');
  if (k === 'ctrl+o') return doMenu('open');
  if (k === 'ctrl+p') return tabAct('print');
  if (k === 'ctrl+f') return openFind();
  if (k === 'ctrl+h') return openSide('history');
  if (k === 'ctrl+j') return openSide('downloads');
  if (k === 'ctrl+shift+n') return newTab(null, { priv: true });
  if (k === 'ctrl+shift+b') return doMenu('favbar');
  if (k === 'f12') return tabAct('devtools');
  if (k === 'ctrl+tab' || k === 'ctrl+shift+tab') { const i = S.tabs.findIndex((t) => t.id === S.active); const n = S.tabs[(i + (k === 'ctrl+tab' ? 1 : -1) + S.tabs.length) % S.tabs.length]; return n && activate(n.id); }
});
// The Inscribe tab: the one open already, or a new one.
function openInscribe(page) {
  const url = INSCRIBE + (page ? '/' + page : '');
  const t = S.tabs.find((x) => isInscribe(x.url));
  if (!t) { const c = cur(); return c && !c.url ? go(url, c) : newTab(url, { mode: 'web3' }); }
  activate(t.id);
  if (!t.label || (page && t.url !== url)) go(url, t);
}
listen('background', ({ payload: on }) => { S.settings.background = on; saveSettings(); render(); });
listen('say', ({ payload: s }) => toast(String(s), 6000));
listen('job', ({ payload: j }) => toast(j.state === 'confirmed' ? `${j.stopped ? 'Stopped, and the locked coins are back' : 'Inscribed'}: ${j.title}` : `${j.title}: ${j.why || 'it needs a look'} (see Inscribe → Jobs)`, 8000));
// The welcome guide's buttons (provider.rs `_ui`: our own pages only).
function openWelcome() {
  const t = S.tabs.find((x) => isWelcome(x.url));
  if (t) { activate(t.id); if (!t.label) go(t.url, t); return; }
  newTab(WELCOME, { mode: 'web2' });
}
listen('ui', ({ payload: p }) => {
  const url = typeof p.url === 'string' ? p.url : '';
  switch (p.do) {
    case 'info': { const t = S.tabs.find((x) => x.label === p.tab); return t && t.id === S.active ? openInfo() : undefined; }
    case 'wallet': case 'profile': case 'people': case 'messages':
      walletView.tab = p.do;
      walletView.row = null;
      if (S.side !== 'wallet') return openSide('wallet');
      renderSide();
      if (p.do === 'profile' && walletView.addrs) loadProfile();
      if (p.do === 'people' && walletView.addrs) loadPeople();
      if (p.do === 'messages' && walletView.addrs) loadMail();
      return;
    case 'settings': case 'history': case 'downloads': case 'sites': case 'saves':
      if (S.side !== p.do) openSide(p.do);
      return;
    case 'favbar': S.settings.favbar = true; saveSettings(); return render();
    case 'private': return newTab(null, { priv: true });
    case 'newtab': return newTab();
    case 'find': return openFind();
    case 'inscribe': return openInscribe(/^[a-z]+$/.test(url) ? url : '');
    case 'theme': { const [chain, txid] = url.split('/'); return setLook({ chain, txid }); }
    case 'web3': return newTab(W3 + (url.startsWith('/') ? url : '/'), { mode: 'web3' });
    case 'web2': return newTab(/^https:\/\//.test(url) ? url : null, { mode: 'web2' });
    case 'homechain': return setHomeChain(url);
    case 'welcome-on': S.settings.welcome = true; return saveSettings();
    case 'welcome-off': S.settings.welcome = false; return saveSettings();
  }
});
listen('approval', ({ payload: a }) => {
  S.approvals.push(a);
  refreshWallet();
  const t = S.tabs.find((x) => x.label === a.tab);
  if (t && t.id !== S.active) activate(t.id);
  render();
});
listen('approval-done', ({ payload: p }) => { S.approvals = S.approvals.filter((x) => x.id !== p.id); render(); });
listen('download', ({ payload: d }) => {
  const i = S.downloads.findIndex((x) => x.url === d.url);
  if (i >= 0) S.downloads[i] = Object.assign(S.downloads[i], d); else S.downloads.unshift(d);
  if (d.state === 'started') toast('Downloading ' + String(d.path || '').split(/[\\/]/).pop());
  if (d.state === 'done') toast('Downloaded to ' + d.path, 5000);
  if (S.side === 'downloads') renderSide();
});
listen('saved', ({ payload: p }) => toast('Saved to ' + p.path, 5000));
listen('pw-saved', ({ payload: p }) => toast(`Password saved for ${p.site}`));
listen('sent', ({ payload: p }) => toast(p.auto ? `${p.site} paid ${p.amount} ${p.unit} by itself (auto-approve): ${String(p.txid).slice(0, 14)}…` : `Sent on ${p.chain} for ${p.site}: ${String(p.txid).slice(0, 14)}…`, p.auto ? 9000 : 6000));
listen('handle', ({ payload: p }) => { if (p.proven) { toast('@' + p.tag + ' proven on the mesh'); if (walletView.addrs && (!S.settings.profiled || (S.side === 'wallet' && walletView.tab === 'profile'))) loadProfile(); } });

async function pollMesh() {
  try { S.mesh = await invoke('mesh_status'); } catch (e) {}
  render();
}

// ---------------------------------------------------------------- start

(async function start() {
  // The layer menus and suggestions are drawn in, before anything is typed.
  makeLayer();
  try { wearLook(await invoke('theme_state')); } catch (e) {}
  const [favs, hist, settings, session] = await Promise.all(['favourites', 'history', 'settings', 'session'].map((n) => invoke('store_get', { name: n }).catch(() => null)));
  S.favs = Array.isArray(favs) ? favs : [];
  S.history = Array.isArray(hist) ? hist : [];
  S.settings = settings && typeof settings === 'object' ? settings : {};
  sendLockAfter();
  await refreshWallet();
  await pollMesh();
  setInterval(pollMesh, 3000);
  // The homepage is a favourite by itself, once: taken off, it stays off.
  if (!S.settings.homeFav) {
    S.settings.homeFav = true;
    saveSettings();
    if (!S.favs.some((f) => isHome(f.url))) {
      S.favs.unshift({ url: HOME, title: 'Arcade Web3', at: Date.now() });
      saveFavs();
    }
  }
  // So is Inscribe, the first of them.
  if (!S.settings.insFav) {
    S.settings.insFav = true;
    saveSettings();
    S.favs = S.favs.filter((f) => !isInscribe(f.url));
    S.favs.unshift({ url: INSCRIBE, title: 'Inscribe', at: Date.now() });
    saveFavs();
  }
  favIcons();
  if (WIN) return adopt();
  // The browser starts on the welcome guide, with the homepage open in the tab beside it; with the guide turned off (its
  // own checkbox, or Mesh & settings), on the homepage, with the last session's tabs beside it.
  // (A phone comes back to the tab it was on; the guide is opened the first time, or each time when that is ticked.)
  const phone = !!window.PHONE;
  if (phone && S.settings.background === undefined) S.settings.background = true;
  const saved = session && Array.isArray(session.tabs) && session.tabs.length;
  // (A link another app opened this with stays in front.)
  if (!phone) for (const u of await invoke('links_take').catch(() => []) || []) newTab(u);
  const asked = cur();
  const guide = S.settings.welcome !== false ? newTab(WELCOME, { mode: 'web2' }) : null;
  const home = phone && !guide && saved ? null : newTab(HOME, { mode: 'web3' });
  if (phone && guide) { S.settings.welcome = false; saveSettings(); }
  // (With the tabs of other windows the browser was closed with, after this window's.)
  const left = phone ? [] : await invoke('sessions_left').catch(() => []) || [];
  const tabs = guide ? [] : (session && Array.isArray(session.tabs) ? session.tabs : []).concat(left).filter((t) => t && t.url && (!home || !isHome(t.url)));
  if (tabs.length) {
    for (const t of tabs) {
      const x = newTab(null, { mode: t.mode });
      x.chain = t.chain || 'doge';
      if (t.pin) { x.pin = true; sortPins(); }
      x.url = t.url;
      x.title = siteName(t.url);
    }
    // (Each restored tab's page is opened when it is picked.)
  }
  if (asked || guide || home) activate((asked || guide || home).id);
  saveSession();
  // A restored tab that was never opened loads when picked.
  const orig = activate;
  activate = function (id) { orig(id); const t = cur(); if (t && !t.label && t.url) go(t.url, t); };
  if (!home && !asked) activate((S.tabs[session.active] || S.tabs[0]).id);
  render();
})();

// A tab of another window let go over this one's top (tab_drop): its page is here now, as it was; it goes in the tab
// line where it was let go.
listen('tab-dropped', ({ payload: p }) => {
  if (!p || !p.tab || S.tabs.some((x) => x.label === p.tab)) return;
  const i = p.info || {};
  const t = { id: S.nextId++, label: p.tab, url: i.url || '', title: i.title || 'New tab', icon: i.icon || '', loading: false, mode: i.mode === 'web3' ? 'web3' : 'web2', chain: i.chain || 'doge', priv: !!i.priv, zoom: i.zoom || 1 };
  const els = [...document.querySelectorAll('#tabs .tab')];
  let at = els.findIndex((el) => { const r = el.getBoundingClientRect(); return p.x < r.left + r.width / 2; });
  if (at < 0) at = S.tabs.length;
  S.tabs.splice(Math.min(at, S.tabs.length), 0, t);
  activate(t.id);
  saveSession();
  render();
});
// This window's tab went into another window (its page moved, it wasn't closed): off this tab line.
listen('tab-left', ({ payload: p }) => {
  const i = S.tabs.findIndex((x) => p && x.label === p.tab);
  if (i < 0) return;
  const t = S.tabs[i];
  S.tabs.splice(i, 1);
  if (!S.tabs.length && WIN) return window.__TAURI__.window.getCurrentWindow().close();
  if (!S.tabs.length) newTab();
  else if (S.active === t.id) activate(S.tabs[Math.min(i, S.tabs.length - 1)].id);
  render();
  saveSession();
});

/** A window a tab was dragged into: it starts with that tab (its page moved here as it was), and nothing else. */
async function adopt() {
  const a = await invoke('win_adopted').catch(() => null);
  const i = (a && a.info) || {};
  const t = { id: S.nextId++, label: (a && a.tab) || null, url: i.url || '', title: i.title || 'New tab', icon: i.icon || '', loading: false, mode: i.mode === 'web3' ? 'web3' : 'web2', chain: i.chain || 'doge', priv: !!i.priv, zoom: i.zoom || 1 };
  S.tabs.push(t);
  activate(t.id);
  if (!t.label && t.url) go(t.url, t);
  const orig = activate;
  activate = function (id) { orig(id); const x = cur(); if (x && !x.label && x.url) go(x.url, x); };
  saveSession();
  render();
}
