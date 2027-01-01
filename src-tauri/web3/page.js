// The Arcade Browser's Web3 pages: chain data read over the Arcade mesh (/_api/x asks the linked arcade).
'use strict';
const $main = document.getElementById('main');
// Block map claims among the inscriptions shown (preview): each gets its picture once it is the claim that counts.
let mapsDue = false;
new MutationObserver(() => {
  if (mapsDue || !document.querySelector('[data-mappic]:not([data-drawn])')) return;
  mapsDue = true;
  requestAnimationFrame(() => { mapsDue = false; HOLDINGS.fillMaps(document.body, homeChain(), x); });
}).observe($main, { childList: true, subtree: true });
const esc = (s) => String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const short = (s, n = 10) => (s && s.length > 2 * n + 1 ? s.slice(0, n) + '…' + s.slice(-n) : s || '');
const parts = location.pathname.split('/').filter(Boolean).map(decodeURIComponent);
const params = new URLSearchParams(location.search);
document.body.classList.toggle('has-i', parts[0] === '_' && (parts[1] === 'inscription' || parts[1] === 'app') && parts.length > 2);

async function x(chain, cmd, req) {
  const r = await fetch('/_api/x', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ chain, cmd, req: req || {} }) });
  const j = await r.json();
  if (j.error) throw new Error(j.error);
  return j.result;
}
async function status() {
  try { return await (await fetch('/_api/status')).json(); } catch (e) { return {}; }
}
function amount(v, dec) {
  if (v == null) return '—';
  dec = dec == null ? 8 : dec;
  let s = BigInt(typeof v === 'string' ? v : Math.round(v)).toString().padStart(dec + 1, '0');
  let w = s.slice(0, s.length - dec), f = s.slice(s.length - dec).replace(/0+$/, '');
  w = w.replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  return f ? w + '.' + f : w;
}
const make = (tag, o) => Object.assign(document.createElement(tag), o);
const when = (t) => (t ? new Date(t * 1000).toLocaleString() : '');
/** How long ago, in a word or two. */
const ago = (t) => { if (!t) return ''; const d = Math.max(0, Date.now() / 1000 - t); return d < 90 ? 'just now' : d < 5400 ? Math.round(d / 60) + ' min ago' : d < 129600 ? Math.round(d / 3600) + ' h ago' : Math.round(d / 86400) + ' days ago'; };
// A number an arcade sent, as a number only: never markup (security review AB-06).
const nm = (v) => (v == null || v === '' ? '—' : Number(v).toLocaleString());
const link = (href, text) => `<a href="${esc(href)}">${esc(text)}</a>`;
const addrLink = (chain, a) => (a ? link(`/_/address/${chain}/${a}`, short(a, 12)) : '<span class="pill">no address</span>');
const txLink = (chain, t) => link(`/_/tx/${chain}/${t}`, short(t, 12));
function openTab(path) {
  fetch('http://arcadewallet.localhost/_open', { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify({ url: path }) }).catch(() => { location.href = path; });
}
/** An action of the browser's own (provider.rs _ui). */
function askBrowser(what, url) {
  fetch('http://arcadewallet.localhost/_ui', { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify({ do: what, url }) }).catch(() => {});
}
function fail(e, what) {
  const m = String(e && e.message || e);
  const gated = /published @handle|claim yours/i.test(m);
  return `<div class="${gated ? 'notice' : 'error'}">${gated
    ? `<b>${esc(what || 'This')} needs your Arcade @name.</b><br>Arcades share index data (inscriptions, tokens, names) with people who have a claimed @name. Open the wallet sidebar, unlock it and set your @name, then reload.`
    : esc(m)}</div>`;
}
function preview(id, ct, text, chain) {
  ct = (ct || '').toLowerCase();
  // A block map claim ("4200000.dogemap"): its picture once it is the claim that counts (HOLDINGS.fillMaps).
  const map = ct.startsWith('text/plain') && HOLDINGS.mapClaim(text);
  if (map && chain) return `<span class="mappic card" data-mappic="${esc(map)}" data-mapid="${esc(id)}" data-chain="${esc(chain)}"><b>${esc(map)}</b></span>`;
  if (ct.startsWith('image/')) return `<img loading="lazy" src="/content/${esc(id)}" alt="">`;
  if (ct.startsWith('text/html') || ct.startsWith('image/svg')) return `<iframe loading="lazy" sandbox="allow-scripts" src="/content/${esc(id)}?on=dark"></iframe>`;
  if (text) return `<div class="txt">${esc(String(text).slice(0, 300))}</div>`;
  return `<div class="txt">${esc(ct || 'content')}</div>`;
}
function insCard(it, chain) {
  const id = it.id || it.txid || it.inscription_id;
  const ct = it.ct || it.content_type || it.type || (it.content && it.content.type);
  const text = it.content && it.content.text;
  const n = it.n != null ? it.n : it.number;
  return `<a class="ins" href="/_/inscription/${esc(id)}${chain ? '?chain=' + chain : ''}"><div class="view">${preview(id, ct, text, chain)}</div><div class="cap"><span>${n != null ? '#' + Number(n).toLocaleString() : short(id, 6)}</span><span>${esc((ct || '').split(';')[0])}</span></div></a>`;
}

// ---------------------------------------------------------------- views

// Every Arcade chain (the browser's chain menu has the same): any of them is read over the mesh, from whichever arcade
// keeps it, not only those the linked arcade keeps itself.
const ALL_CHAINS = ARC.CHAINS;
const coinPic = (k) => (ARC.of(k) ? `/_static/coins/${k}${/^btc/.test(k) ? '.svg' : '.png'}` : '/_static/logo.png');
const coin = (k) => `<img class="coin" src="${coinPic(k)}" alt="">`;
const chainName = (k) => (ARC.of(k) || {}).name || k;

/** The chain this page opens on: the user's home chain (web3.rs puts it in the page), else Dogecoin. */
const homeChain = () => (ARC.of(document.documentElement.dataset.home) ? document.documentElement.dataset.home : 'doge');
// ---------------------------------------------------------------- lanes: rows that move by themselves
// A lane is a row of cards that drifts sideways on its own, round and round (its cards drawn twice when they are wider
// than the screen), and stops while a finger or the mouse is on it, a little after a swipe, or for anyone who asked
// their system for less motion. A "flow" lane turns its cards in 3D as they pass the middle.
const lane = (cards, cls = '') => (cards.length ? `<div class="lane ${cls}"><div class="track">${cards.join('')}</div></div>` : '');
const LANES = new Set();
/** The classic home page (still tables and grids, no lanes), when the user picked it; kept in this browser. */
const CLASSIC = (() => { try { return localStorage.getItem('w3view') === 'classic'; } catch (e) { return false; } })();
if (CLASSIC) document.documentElement.classList.add('classic');
const still = matchMedia('(prefers-reduced-motion: reduce)');
function startLanes(root = document) {
  root.querySelectorAll('.lane:not([data-on])').forEach((l) => {
    l.dataset.on = '1';
    const L = { l, t: l.firstElementChild, pos: 0, half: 0, rest: 0, speed: l.classList.contains('flow') ? 22 : l.classList.contains('slow') ? 14 : 26 };
    const twice = () => {
      if (L.half || L.t.scrollWidth <= l.clientWidth + 4) return;
      const n = L.t.children.length;
      for (let i = 0; i < n; i++) {
        const c = L.t.children[i].cloneNode(true);
        c.setAttribute('aria-hidden', 'true');
        c.querySelectorAll('a,button').forEach((a) => a.setAttribute('tabindex', '-1'));
        if (c.matches('a,button')) c.setAttribute('tabindex', '-1');
        L.t.append(c);
      }
      L.half = L.t.scrollWidth / 2;
    };
    L.twice = twice;
    const hold = (ms) => { L.rest = performance.now() + ms; };
    l.addEventListener('pointerenter', (e) => { if (e.pointerType === 'mouse') L.over = true; });
    l.addEventListener('pointerleave', () => { L.over = false; hold(1500); });
    l.addEventListener('pointerdown', () => hold(4000));
    l.addEventListener('touchstart', () => hold(4000), { passive: true });
    l.addEventListener('wheel', () => hold(4000), { passive: true });
    l.addEventListener('focusin', () => hold(6000));
    // A mouse drags the row sideways, as a finger swipes it, and lets it glide when let go. Only a click that didn't move
    // opens the card under it. (A finger or pen keeps the browser's own swipe.)
    l.addEventListener('pointerdown', (e) => {
      if (e.pointerType !== 'mouse' || e.button !== 0) return;
      L.drag = { x: e.clientX, at: l.scrollLeft, moved: false, id: e.pointerId, last: [[performance.now(), e.clientX]] };
      L.glide = 0;
    });
    l.addEventListener('pointermove', (e) => {
      const d = L.drag;
      if (!d || e.pointerId !== d.id) return;
      if (!(e.buttons & 1)) { L.drag = null; return; }
      const dx = e.clientX - d.x;
      if (!d.moved && Math.abs(dx) < 6) return;
      if (!d.moved) {
        d.moved = true;
        l.classList.add('dragging');
        try { l.setPointerCapture(e.pointerId); } catch (_) {}
        if (typeof letGo === 'function') letGo();
        const sel = getSelection && getSelection();
        if (sel && !sel.isCollapsed) sel.removeAllRanges();
      }
      let x = d.at - dx;
      if (L.half) { while (x < 0) { x += L.half; d.at += L.half; } while (x >= L.half) { x -= L.half; d.at -= L.half; } }
      l.scrollLeft = L.pos = x;
      d.last.push([performance.now(), e.clientX]);
      if (d.last.length > 6) d.last.shift();
      hold(4000);
    });
    const drop = (e) => {
      const d = L.drag;
      if (!d || (e && e.pointerId !== d.id)) return;
      L.drag = null;
      l.classList.remove('dragging');
      if (!d.moved) return;
      // (The click that ends a drag opens nothing.)
      L.noClick = performance.now() + 50;
      const [a, b] = [d.last[0], d.last[d.last.length - 1]];
      const ms = b[0] - a[0];
      L.glide = ms > 0 && performance.now() - b[0] < 80 ? Math.max(-4000, Math.min(4000, -(b[1] - a[1]) / ms * 1000)) : 0;
      hold(4000);
    };
    l.addEventListener('pointerup', drop);
    l.addEventListener('pointercancel', drop);
    l.addEventListener('lostpointercapture', drop);
    l.addEventListener('click', (e) => { if (L.noClick && performance.now() < L.noClick) { e.preventDefault(); e.stopPropagation(); } }, true);
    l.addEventListener('dragstart', (e) => e.preventDefault());
    LANES.add(L);
  });
  if (!startLanes.on) { startLanes.on = true; requestAnimationFrame(tickLanes); }
}
let laneAt = 0;
function tickLanes(now) {
  const dt = Math.min(0.05, (now - (laneAt || now)) / 1000);
  laneAt = now;
  for (const L of LANES) {
    if (!L.l.isConnected) { LANES.delete(L); continue; }
    if (document.hidden) continue;
    L.twice();
    // (Where the user put it, if they did.)
    if (Math.abs(L.l.scrollLeft - L.pos) > 2) L.pos = L.l.scrollLeft;
    // (Let go of after a mouse drag: it glides on, slowing.)
    if (L.glide && !L.drag) {
      L.pos += L.glide * dt;
      if (L.half) { while (L.pos < 0) L.pos += L.half; while (L.pos >= L.half) L.pos -= L.half; }
      L.l.scrollLeft = L.pos;
      L.pos = L.l.scrollLeft;
      L.glide *= Math.pow(0.04, dt);
      if (Math.abs(L.glide) < 8) L.glide = 0;
    }
    if (!still.matches && !L.over && now > L.rest && L.half) {
      L.pos += L.speed * dt;
      if (L.pos >= L.half) L.pos -= L.half;
      L.l.scrollLeft = L.pos;
    } else if (L.half && L.pos >= L.half) { L.pos -= L.half; L.l.scrollLeft = L.pos; }
    if (L.l.classList.contains('flow')) {
      const r = L.l.getBoundingClientRect(), mid = r.left + r.width / 2, half = r.width / 2 || 1;
      for (const c of L.t.children) {
        const b = c.getBoundingClientRect();
        if (b.right < r.left - 50 || b.left > r.right + 50) continue;
        const d = Math.max(-1, Math.min(1, (b.left + b.width / 2 - mid) / half));
        c.style.transform = `rotateY(${(-d * 48).toFixed(1)}deg) scale(${(1 - Math.abs(d) * 0.22).toFixed(3)})`;
        c.style.opacity = (1 - Math.abs(d) * 0.45).toFixed(2);
        c.style.zIndex = String(100 - Math.round(Math.abs(d) * 50));
      }
    }
  }
  requestAnimationFrame(tickLanes);
}

function markHome() {
  const h = document.documentElement.dataset.home;
  document.querySelectorAll('[data-pick]').forEach((a) => a.classList.toggle('home', a.dataset.pick === h));
}
// A chain right-clicked or held down: make it the home chain.
let menu = null;
const shutMenu = () => { if (menu) menu.remove(); menu = null; };
function homeMenu(a, x, y) {
  shutMenu();
  const k = a.dataset.pick, is = document.documentElement.dataset.home === k;
  menu = make('div', { className: 'pickmenu' });
  menu.innerHTML = `<b>${coin(k)}${esc(chainName(k))}</b><button class="btn">${is ? 'Stop using as home chain' : 'Set as home chain'}</button><small>${is ? 'This page opens on it, and new tabs start with it.' : 'This page opens on it, and new tabs start with it.'}</small>`;
  document.body.append(menu);
  const r = a.getBoundingClientRect();
  x = x || r.left; y = y || r.bottom;
  menu.style.left = Math.max(8, Math.min(x, innerWidth - menu.offsetWidth - 8)) + 'px';
  menu.style.top = Math.max(8, Math.min(y, innerHeight - menu.offsetHeight - 8)) + 'px';
  const b = menu.querySelector('button');
  b.focus();
  b.onclick = () => {
    document.documentElement.dataset.home = is ? '' : k; markHome(); askBrowser('homechain', is ? '' : k); shutMenu();
    // (The card it went to bows.)
    document.querySelectorAll(`[data-pick="${k}"]`).forEach((c) => { c.classList.remove('crowned'); void c.offsetWidth; c.classList.add('crowned'); });
    if (!is && params.get('chain') !== k) setTimeout(() => { location.href = '/?chain=' + k; }, 700);
  };
}
document.addEventListener('contextmenu', (ev) => {
  const a = ev.target.closest && ev.target.closest('[data-pick]');
  shutMenu();
  if (!a) return;
  ev.preventDefault();
  // (A phone's long press: the hold opens the menu once its ring has filled.)
  if (!document.documentElement.dataset.phone) homeMenu(a, ev.clientX, ev.clientY);
});
// Held down: the card sinks and a ring fills round it, then the menu opens (on a phone too: the app leaves chain cards
// to this page, so it doesn't hang on the phone telling a held link apart from words).
// Let go, leaving the card itself, or (a finger or pen) a move past HOLD_SLOP, a swipe, stops it: not moving between the card's own
// parts (its picture, its name), which once stopped it part way. While a card is held nothing is selected or dragged,
// so no text lights up round the carousel (on a phone too, where a press the app can't place selects words).
const HOLD_SLOP = 10;
let holdT = 0, held = null, heldAt = null;
const inPicks = (t) => !!(t && t.closest && t.closest('[data-pick], .lane.chains, .chainpick'));
document.addEventListener('pointerdown', (ev) => {
  const a = ev.target.closest && ev.target.closest('[data-pick]');
  if (!a || ev.button > 0) return;
  // (A mouse: no text selection and no link drag from here; the click still comes.)
  if (ev.pointerType === 'mouse') ev.preventDefault();
  held = a;
  heldAt = [ev.clientX, ev.clientY];
  a.classList.add('holding');
  document.documentElement.classList.add('holdingchain');
  clearTimeout(holdT);
  holdT = setTimeout(() => {
    if (held !== a) return;
    a.classList.remove('holding');
    a.classList.add('heldnow');
    setTimeout(() => a.classList.remove('heldnow'), 600);
    a.dataset.held = '1';
    const sel = getSelection && getSelection();
    if (sel && !sel.isCollapsed) sel.removeAllRanges();
    homeMenu(a);
  }, 650);
});
const letGo = () => {
  clearTimeout(holdT);
  if (held) held.classList.remove('holding');
  held = null;
  heldAt = null;
  document.documentElement.classList.remove('holdingchain');
};
['pointerup', 'pointercancel'].forEach((t) => document.addEventListener(t, letGo, true));
// Leaving the held card itself (pointerleave doesn't bubble: seen here only for the element it left).
document.addEventListener('pointerleave', (ev) => { if (held && ev.target === held) letGo(); }, true);
document.addEventListener('pointermove', (ev) => {
  if (held && heldAt && ev.pointerType !== 'mouse' && Math.hypot(ev.clientX - heldAt[0], ev.clientY - heldAt[1]) > HOLD_SLOP) letGo();
}, { passive: true });
addEventListener('scroll', letGo, { passive: true });
document.addEventListener('selectstart', (ev) => { if (held || inPicks(ev.target)) ev.preventDefault(); });
document.addEventListener('dragstart', (ev) => { if (inPicks(ev.target)) ev.preventDefault(); });
// A short tap with a finger or pen opens the chain it began on. (The card sinks while pressed and the lane tilts it,
// so the phone's own tap, placed where the finger lifts, often found the gap beside the card and was lost.)
let tapA = null, tapAt = null;
document.addEventListener('pointerdown', (ev) => {
  const a = ev.target.closest && ev.target.closest('[data-pick]');
  tapA = a && ev.pointerType !== 'mouse' && ev.isPrimary ? a : null;
  tapAt = tapA ? [ev.clientX, ev.clientY] : null;
}, true);
document.addEventListener('pointercancel', () => { tapA = null; }, true);
document.addEventListener('pointerup', (ev) => {
  const a = tapA;
  tapA = null;
  if (!a || a.dataset.held || !tapAt || Math.hypot(ev.clientX - tapAt[0], ev.clientY - tapAt[1]) > HOLD_SLOP) return;
  a.dataset.tapped = '1';
  document.querySelectorAll('[data-pick]').forEach((c) => c.classList.toggle('on', c.dataset.pick === a.dataset.pick));
  location.href = a.href;
}, true);
document.addEventListener('click', (ev) => {
  const a = ev.target.closest && ev.target.closest('[data-pick]');
  if (a && a.dataset.held) { ev.preventDefault(); delete a.dataset.held; }
  if (a && a.dataset.tapped) { ev.preventDefault(); delete a.dataset.tapped; }
}, true);
document.addEventListener('mousedown', (ev) => { if (menu && !menu.contains(ev.target)) shutMenu(); });
document.addEventListener('keydown', (ev) => { if (ev.key === 'Escape') shutMenu(); });
addEventListener('scroll', shutMenu, { passive: true });

async function home() {
  const st = await status();
  // The linked arcade's own chains first marked as such; every other chain is asked of the mesh.
  const own = new Set((st.chains || []).map((c) => c.key));
  const extra = (st.chains || []).filter((c) => c.key && !ALL_CHAINS.some((a) => a.key === c.key)).map((c) => ({ key: c.key, name: c.name || c.key }));
  const chains = ALL_CHAINS.concat(extra);
  const chain = params.get('chain') || homeChain();
  document.title = 'Web3 · Arcade';
  const tab = EXPLORE.known(params.get('tab')) ? params.get('tab') : 'home';
  // (Never focused by itself on a phone, nor when a tab was asked for: no keyboard popping up over what was opened.)
  let html = `<div class="hero${tab === 'home' ? '' : ' low'}"><h1>Explore <span style="color:var(--gold)">Web3</span></h1><p>Names, addresses, inscriptions, tokens and apps on every Arcade chain, straight from the mesh.</p>
  <form class="search" id="sf"><input id="q" placeholder="${esc(ARC.example(chain))} · an address · a txid · @name · \$TICK · a block"><button>Go</button></form>
  <div id="sugg"></div><button type="button" class="viewbtn" id="viewbtn" title="${CLASSIC ? 'Moving lanes and 3D chains' : 'Still tables and grids, as before'}">${CLASSIC ? '✦ Moving view' : '▦ Classic view'}</button></div>
  ${CLASSIC ? `<div class="chainpick">${chains.filter((c) => !c.test).map((c) => pick(c)).join('')}</div>
  <div class="chainpick test"><span class="lab">Testnets</span>${chains.filter((c) => c.test).map((c) => pick(c)).join('')}</div>`
    : `${lane(chains.filter((c) => !c.test).map((c) => pick(c)), 'flow chains')}
  <div class="lanelab">Testnets</div>${lane(chains.filter((c) => c.test).map((c) => pick(c)), 'flow chains test')}`}`;
  function pick(c) { return `<a class="${CLASSIC ? '' : 'chaincard'}${c.key === chain ? ' on' : ''}" href="/?chain=${esc(c.key)}" data-pick="${esc(c.key)}" title="${own.has(c.key) ? 'Kept by the arcade this browser is linked to' : 'Read from an arcade on the mesh that keeps it'}${document.documentElement.dataset.phone ? '' : '. Right-click: home chain'}">${coin(c.key)}<span>${esc(c.name)}</span></a>`; }
  $main.innerHTML = html + `<nav class="xtabs">${EXPLORE.tabs(chain, tab)}</nav><div id="ov"><div class="loading">Reading ${esc(chainName(chain))}…</div></div>`;
  markHome();
  hookSearch(chain);
  startLanes();
  document.getElementById('viewbtn').onclick = () => { try { localStorage.setItem('w3view', CLASSIC ? '' : 'classic'); } catch (e) { /* kept for this page only */ } location.reload(); };
  const SUG = { list: [], was: '' };
  // What can be searched, drifting by under the box: real names, ticks and numbers of this chain once they're read.
  const suggest = (more) => {
    for (const m of more || []) if (m && m[1] && !SUG.list.some((x) => x[1] === m[1])) SUG.list.push(m);
    const hints = [['a site', ARC.example(chain)], ...SUG.list, ['@name', '@'], ['$TICK', '$'], ['#number', '#'], ['an address', ''], ['a txid', '']];
    const h = lane(hints.map(([k, q]) => `<button type="button" class="sug" data-q="${esc(q)}"><small>${esc(k)}</small>${q && q.length > 1 ? `<b>${esc(short(q, 9))}</b>` : ''}</button>`), 'slow sugglane');
    if (h === SUG.was) return;
    document.getElementById('sugg').innerHTML = SUG.was = h;
    startLanes(document.getElementById('sugg'));
  };
  suggest();
  document.getElementById('sugg').onclick = (ev) => {
    const b = ev.target.closest('[data-q]');
    if (!b) return;
    const q = b.dataset.q, box = document.getElementById('q');
    // (A whole thing to look up goes at once; a start of one is put in the box to finish.)
    if (q.length > 1) { location.href = route(chain, q); return; }
    box.value = q; box.focus();
  };
  // Two real sites of this chain, from its registry of sites (deployed ones first).
  x(chain, 'explorer.sites', { all: true }).then((r) => {
    const l = (r.names || []).filter((n) => n && n.name && n.name !== ARC.example(chain).split('/').pop());
    const best = [...l.filter((n) => n.kind === 'deploy'), ...l.filter((n) => n.kind !== 'deploy')].slice(0, 2);
    suggest(best.map((n) => ['a site', n.name]));
  }).catch(() => { /* no arcade keeps its sites just now */ });
  const $ov = document.getElementById('ov');
  // A tab asked for: the page opens at the row of tabs, showing it (the search box isn't focused).
  if (tab !== 'home') {
    document.title = document.querySelector('.xtabs .on').textContent + ' · ' + chainName(chain);
    requestAnimationFrame(() => document.querySelector('.xtabs').scrollIntoView({ block: 'start' }));
    return EXPLORE.view(chain, tab, $ov);
  }
  if (!document.documentElement.dataset.phone && !params.get('chain')) document.getElementById('q').focus({ preventScroll: true });
  let last = {};
  // (In the order they are shown; each is written again only when it changed.)
  const PARTS = ['stats', 'latest', 'rich', 'blocks', 'waiting', 'tokens', 'dunes', 'names', 'kinds', 'maps', 'colls', 'feed'], was = {};
  const WIDE = CLASSIC ? ['stats', 'latest', 'colls', 'feed'] : PARTS; // (In the moving view every row is a lane across the page.)
  const put = (k, h) => {
    if (was[k] === h || (!h && !was[k])) return;
    if (!document.getElementById('ov_stats')) $ov.innerHTML = `<div class="front">${PARTS.map((p) => `<section id="ov_${p}"${WIDE.includes(p) ? ' class="wide"' : ''} hidden></section>`).join('')}</div>`;
    const el = document.getElementById('ov_' + k);
    el.innerHTML = was[k] = h;
    el.hidden = !h;
    startLanes(el);
  };
  const all = (tab, t) => `<h2>${t}<a class="all" href="/?chain=${esc(chain)}&tab=${tab}">See all</a></h2>`;
  // The classic overview: still tables and grids, as it was before the lanes (the button at the top of the page).
  const drawClassic = (s) => {
    const n = (v) => (v != null ? Number(v).toLocaleString() : s.filling ? '…' : '—');
    const stat = (k, v) => `<div class="stat"><div class="k">${k}</div><div class="v">${v}</div></div>`;
    put('stats', `<div class="stats">${stat('Block height', link('/_/block/' + chain + '/' + s.tip, Number(s.tip).toLocaleString()))}${stat('Inscriptions', n(s.inscriptions))}${stat('Tokens', n(s.ticks))}${s.names && s.names[0] ? stat('Names', n(s.names[0])) : ''}${stat('Waiting transactions', s.mempool ? Number(s.mempool.count).toLocaleString() : '—')}${s.rich ? stat('Addresses with coins', n(s.rich.holders)) + stat(`${esc(s.rich.unit || 'Coins')} in all`, amount(s.rich.total, s.rich.decimals).split('.')[0]) : ''}</div>`
      + (s.gated ? '<div class="notice">Arcades share inscriptions, tokens and names with people who have an Arcade @name. Set yours in the wallet, and they show here.</div>' : ''));
    if ((s.latest || []).length) put('latest', `${all('inscriptions', 'Latest inscriptions')}<div class="grid">${s.latest.slice(0, 12).map((i) => insCard(i, chain)).join('')}</div>`);
    if ((s.blocks || []).length) {
      // (An arcade that borrows the chain knows its blocks' headers only.)
      const txs = s.blocks.some((b) => b.txs != null), ins = s.blocks.some((b) => b.inscriptions != null);
      put('blocks', `${all('blocks', 'Latest blocks')}<div class="card"><table><tr><th>Height</th><th>Time</th>${txs ? '<th class="num">Transactions</th>' : ''}${ins ? '<th class="num">Inscriptions</th>' : ''}</tr>${s.blocks.slice(0, 8).map((b) => `<tr><td>${link('/_/block/' + chain + '/' + b.height, b.height)}</td><td>${when(b.time)}</td>${txs ? `<td class="num">${nm(b.txs)}</td>` : ''}${ins ? `<td class="num">${nm(b.inscriptions)}</td>` : ''}</tr>`).join('')}</table></div>`);
    }
    if ((s.tokens || []).length) put('tokens', `${all('tokens', 'New tokens')}<div class="card"><table><tr><th>Tick</th><th>Deployer</th><th class="num">Minted</th></tr>${s.tokens.slice(0, 8).map((t) => `<tr><td>${link('/_/token/' + chain + '/' + t.tick, t.shown || t.tick)}</td><td>${t.deployer ? link(`/_/address/${chain}/${t.deployer}`, short(t.deployer, 6)) : ''}</td><td class="num">${amount(t.minted, t.dec)} / ${amount(t.supply, t.dec)}</td></tr>`).join('')}</table></div>`);
    if ((s.name_rows || []).length) put('names', `${all('names', 'New names')}<div class="card"><table>${s.name_rows.slice(0, 8).map((n) => `<tr><td>${link(sitePath(n.name, '', chain), n.name)}</td><td class="num">#${Number(n.number).toLocaleString()}</td></tr>`).join('')}</table></div>`);
    suggest([...(s.tokens || []).slice(0, 2).map((t) => ['a token', '$' + (t.shown || t.tick)]), s.latest && s.latest[0] && s.latest[0].n != null ? ['an inscription', '#' + s.latest[0].n] : null, s.tip ? ['a block', String(s.tip)] : null]);
  };
  const draw = (s) => {
    const n = (v) => (v != null ? Number(v).toLocaleString() : s.filling ? '…' : '—');
    const stat = (k, v, href) => `<a class="stat" href="${esc(href)}"><div class="k">${k}</div><div class="v">${v}</div></a>`;
    const tabAt = (t) => `/?chain=${esc(chain)}&tab=${t}`;
    put('stats', lane([stat('Block height', Number(s.tip).toLocaleString(), '/_/block/' + chain + '/' + s.tip), stat('Inscriptions', n(s.inscriptions), tabAt('inscriptions')), stat('Tokens', n(s.ticks), tabAt('tokens')),
      s.names && s.names[0] ? stat('Names', n(s.names[0]), tabAt('names')) : '', stat('Waiting transactions', s.mempool ? Number(s.mempool.count).toLocaleString() : '—', tabAt('mempool')),
      s.rich ? stat('Addresses with coins', n(s.rich.holders), tabAt('rich')) : '', s.rich ? stat(`${esc(s.rich.unit || 'Coins')} in all`, amount(s.rich.total, s.rich.decimals).split('.')[0], tabAt('rich')) : ''].filter(Boolean), 'stats')
      + (s.gated ? '<div class="notice">Arcades share inscriptions, tokens and names with people who have an Arcade @name. Set yours in the wallet, and they show here.</div>' : ''));
    if ((s.latest || []).length) put('latest', all('inscriptions', 'Latest inscriptions') + lane(s.latest.slice(0, 16).map((i) => insCard(i, chain))));
    if ((s.blocks || []).length) {
      // (An arcade that borrows the chain knows its blocks' headers only.)
      const txs = s.blocks.some((b) => b.txs != null), ins = s.blocks.some((b) => b.inscriptions != null);
      // As the chain draws them: blocks joined one to the next, the newest first; swiped sideways.
      put('blocks', all('blocks', 'Latest blocks') + `<div class="lane still blocks"><div class="track">${s.blocks.slice(0, 12).map((b, k) => `<a class="blk${k ? '' : ' newest'}" href="/_/block/${esc(chain)}/${esc(b.height)}"><span class="cube"><span class="ctop"></span><span class="cside"></span><span class="face">${coin(chain)}<b>${Number(b.height).toLocaleString()}</b>${txs ? `<span>${b.txs == null ? '—' : Number(b.txs).toLocaleString()} tx</span>` : ''}${ins ? `<span>${b.inscriptions == null ? '—' : Number(b.inscriptions).toLocaleString()} inscr.</span>` : ''}<small>${ago(b.time)}</small></span></span></a>`).join('')}</div></div>`);
    }
    if ((s.tokens || []).length) put('tokens', all('tokens', 'New tokens') + lane(s.tokens.slice(0, 12).map((t) => { let p = 0; try { p = Number(BigInt(t.minted || 0) * 1000n / (BigInt(t.supply || 0) || 1n)) / 10; } catch (e) {} return `<a class="tile tok" href="/_/token/${esc(chain)}/${esc(t.tick)}"><b>$${esc(t.shown || t.tick)}</b><i class="bar"><i style="width:${Math.min(100, p)}%"></i></i><small>${Math.min(100, p).toFixed(1)}% minted</small><small>${amount(t.supply, t.dec).split('.')[0]} supply</small></a>`; })));
    if ((s.name_rows || []).length) put('names', all('names', 'New names') + lane(s.name_rows.slice(0, 12).map((n) => `<a class="tile name" href="${esc(sitePath(n.name, '', chain))}">${coin(chain)}<b>${esc(n.name)}</b><small>#${Number(n.number).toLocaleString()}</small></a>`)));
    // (Real things to look up, for the line under the search box.)
    suggest([...(s.tokens || []).slice(0, 2).map((t) => ['a token', '$' + (t.shown || t.tick)]), s.latest && s.latest[0] && s.latest[0].n != null ? ['an inscription', '#' + s.latest[0].n] : null, s.tip ? ['a block', String(s.tip)] : null]);
  };
  // The linked arcade's summary, then what it lacks: one that only borrows this chain counts no inscriptions, tokens or
  // names, but asks an arcade that keeps them when they are asked for by name.
  const read = async () => {
    const s = await x(chain, 'explorer.summary', {});
    document.querySelector('.xtabs').innerHTML = EXPLORE.tabs(chain, 'home', s);
    const arc = /^arc/.test(chain); // (ARCADE's own are in its ledger.)
    const want = [
      ['inscriptions', arc ? 'explorer.ledger_inscriptions' : 'explorer.inscriptions', arc ? 1 : 12, (v) => { s.inscriptions = v.total; if (!arc) s.latest = v.items; }],
      ['ticks', arc ? 'explorer.ledger_tokens' : 'explorer.tokens', arc ? 1 : 8, (v) => { s.ticks = v.total; if (!arc) s.tokens = v.items; }],
      ['names', 'explorer.names', 8, (v) => { s.names = v.counts || [v.total]; s.name_rows = v.items; }],
    ].filter((w) => s[w[0]] == null);
    // (Asked again a minute later: what was shown stays until its answer is here.)
    const keep = () => { const o = { ...s }; for (const k of ['inscriptions', 'latest', 'ticks', 'tokens', 'names', 'name_rows', 'rich']) if (o[k] == null) o[k] = last[k]; return o; };
    s.filling = want.length > 0;
    draw(keep());
    await Promise.all(want.map(([, cmd, n, put]) => x(chain, cmd, { n, limit: n }).then((v) => { put(v); draw(keep()); }, (e) => { if (/published @handle/.test(String(e && e.message || e))) s.gated = true; })));
    s.filling = false;
    (CLASSIC ? drawClassic : draw)(last = keep());
    await EXPLORE.front(chain, s, put, all, (rich) => { s.rich = rich; (CLASSIC ? drawClassic : draw)(last = keep()); });
  };
  try {
    await read();
  } catch (e) {
    $ov.innerHTML = /no arcade|not installed|keeps|isn't kept|unknown chain/i.test(String(e && e.message || e))
      ? `<div class="notice"><b>No arcade on the mesh is serving ${esc((chains.find((c) => c.key === chain) || {}).name || chain)} right now.</b><br>${esc(String(e && e.message || e))}</div>`
      : fail(e);
  }
  // New blocks by themselves, while the page is looked at.
  let busy = false;
  setInterval(() => { if (document.hidden || busy) return; busy = true; read().catch(() => {}).finally(() => { busy = false; }); }, 60000);
}

function hookSearch(chain) {
  const f = document.getElementById('sf');
  if (!f) return;
  f.onsubmit = (ev) => { ev.preventDefault(); const q = document.getElementById('q').value.trim(); if (q) location.href = route(chain, q); };
}

/** What the user typed, as a page (the browser's address bar does the same). */
function route(chain, q) {
  q = q.trim();
  // "pepe/ribbit.pepe": the chain named first.
  const on = ARC.split(q);
  if (on.chain) { chain = on.chain; q = on.rest; }
  if (/^@[a-z0-9_.-]+$/i.test(q)) return '/_/tag/' + q.slice(1).toLowerCase();
  if (/^\$\S+$/.test(q)) return `/_/token/${chain}/${encodeURIComponent(q.slice(1).toLowerCase())}`;
  if (/^[0-9a-f]{64}i\d+$/i.test(q)) return '/_/inscription/' + q.toLowerCase() + '?chain=' + chain;
  if (/^[0-9a-f]{64}$/i.test(q)) return `/_/tx/${chain}/${q.toLowerCase()}`;
  if (/^#\d+$/.test(q)) return '/_/inscription/' + q.slice(1) + '?chain=' + chain;
  if (/^\d+$/.test(q)) return `/_/block/${chain}/${q}`;
  if (/^[a-z0-9-]+(\.[a-z0-9-]+)+$/i.test(q)) return sitePath(q, '', chain);
  if (/^[a-z0-9-]+(\.[a-z0-9-]+)+\/.*$/i.test(q)) { const [n, ...p] = q.split('/'); return sitePath(n, p.join('/'), chain); }
  if (/^[a-zA-Z0-9]{25,74}$/.test(q)) return `/_/address/${ARC.addressChain(q, chain) || chain}/${q}`;
  return `/_/search/${chain}/${encodeURIComponent(q)}`;
}

// What an address holds (read by ui/holdings.js, as the wallet's own lists are). An arcade that keeps the chain with its indexes answers explorer.address in full. One that only
// borrows it knows the unspent coins and nothing else (its `note`): the rest is then read piece by piece, from reads
// arcades pass on to one that keeps the index: the history (explorer.activity), the inscriptions held (explorer.held),
// what the small ones say (/_api/texts, from their own transactions) and each token's holders (explorer.token).
async function address(chain, a) {
  document.title = short(a, 6) + ' · ' + chainName(chain);
  const t20 = (ARC.of(chain) || {}).t20 || 'Tokens';
  const S = { ...HOLDINGS.fresh(), shown: { nft: 60, items: 60, maps: 100, other: 60, hist: 100 }, tab: 'nft' };
  $main.innerHTML = `<div id="ah"></div><div class="tabs" id="wt"></div><div id="wv"></div>`;
  const wait = (what) => `<div class="loading">Reading ${what} from the mesh…</div>`;
  const more = (k, n) => (n > S.shown[k] ? `<p><button class="btn ghost" data-more="${k}">Show more (${(n - S.shown[k]).toLocaleString()} left)</button></p>` : '');
  const grid = (k, list) => `<div class="grid">${list.slice(0, S.shown[k]).map((i) => insCard(i, chain)).join('')}</div>` + more(k, list.length);
  const count = (l, err) => (l ? ` (${l.length.toLocaleString()})` : err ? ' (?)' : ' …');
  const views = {
    nft: () => (S.nft ? (S.nft.length || (S.items || []).length ? ((S.items || []).length ? `<h3 class="hsub">Matrix protocol collections</h3>${views.items()}` : '') + (S.nft.length ? `${(S.items || []).length ? '<h3 class="hsub">Inscriptions</h3>' : ''}${grid('nft', S.nft)}` : '') : '<div class="sub">No pictures or pages held here.</div>') : S.insErr ? fail(S.insErr, 'The list of inscriptions held here') : wait('its inscriptions')),
    items: () => (S.items && S.items.length ? `<div class="grid">${S.items.slice(0, S.shown.items).map((i) => `<a class="ins" href="/_/inscription/${esc(i.id)}?chain=${chain}"><div class="view citem-box" data-citem="${esc(i.id)}"><span class="cimiss">…</span></div><div class="cap"><span>${i.item && i.item.n != null ? '#' + Number(i.item.n).toLocaleString() : i.itemErr ? 'didn’t count' : short(i.id, 6)}</span><span data-cnames></span></div></a>`).join('')}</div>` + more('items', S.items.length) : '<div class="sub">No collection items held here.</div>'),
    other: () => (S.other ? (S.other.length ? grid('other', S.other) : '<div class="sub">Nothing else inscribed here.</div>') : S.insErr ? fail(S.insErr, 'The list of inscriptions held here') : wait('its inscriptions')),
    maps: () => (S.maps ? (S.maps.length ? `<div class="card"><table>${S.maps.slice(0, S.shown.maps).map((m) => `<tr><td><span class="mappic" data-mappic="${esc(m.name)}"><b>${esc(m.name.split('.')[0])}</b></span></td><td>${esc(m.name)}${m.first === false ? ' <span class="pill">claimed earlier by someone else</span>' : ''}</td><td class="num">${m.n != null ? '#' + esc(Number(m.n).toLocaleString()) + ' · ' : ''}${link('/_/inscription/' + m.id + '?chain=' + chain, 'inscription')}</td></tr>`).join('')}</table></div>` + more('maps', S.maps.length) : '<div class="sub">No maps held here.</div>') : S.mapErr ? fail(S.mapErr, 'The maps held here') : wait('its maps')),
    names: () => (S.names ? (S.names.length ? `<div class="card"><table>${S.names.map((n) => `<tr><td>${link(sitePath(n.name, '', chain), n.name)}${n.first === false ? ' <span class="pill">claimed earlier by someone else</span>' : ''}</td><td class="num">${n.id ? link('/_/inscription/' + n.id + '?chain=' + chain, 'inscription') : ''}</td></tr>`).join('')}</table></div>` : '<div class="sub">No names.</div>') : S.insErr ? fail(S.insErr, 'The list of names held here') : wait('its names')),
    tok: () => (S.toks ? (S.toks.length ? `<div class="card"><table><tr><th>Tick</th><th class="num">Balance</th><th class="num">Transferable</th></tr>${S.toks.map((t) => `<tr><td>${link('/_/token/' + chain + '/' + encodeURIComponent(t.tick), t.shown || t.tick)}</td><td class="num">${t.overall == null ? `<span class="pill" title="${esc(t.why || '')}">not readable yet</span>` : amount(t.overall, t.dec)}</td><td class="num">${t.overall == null ? '' : amount(t.transferable, t.dec)}</td></tr>`).join('')}</table></div>${S.tokNote ? `<div class="sub">${esc(S.tokNote)}</div>` : ''}` : `<div class="sub">No ${t20 === 'Tokens' ? 'tokens' : esc(t20) + ' tokens'} found.${S.tokNote ? ' ' + esc(S.tokNote) : ''}</div>`) : S.tokErr || S.insErr ? fail(S.tokErr || S.insErr, 'The tokens held here') : wait('its tokens')),
    dunes: () => (S.dunes ? (S.dunes.length ? `<div class="card"><table><tr><th>Dune</th><th>Id</th><th class="num">Balance</th><th class="num">Coins holding it</th></tr>${S.dunes.map((d) => `<tr><td>${esc(d.spaced_name || d.name || d.id)}${d.symbol ? ' ' + esc(d.symbol) : ''}</td><td class="mono">${esc(d.id)}</td><td class="num">${amount(d.amount, d.divisibility || 0)}</td><td class="num">${d.coins == null ? '' : esc(d.coins)}</td></tr>`).join('')}</table></div>` : S.duneUnread ? '' : '<div class="sub">No dunes held here.</div>') + (S.duneUnread ? `<div class="notice">${S.duneUnread} more coin${S.duneUnread > 1 ? 's' : ''} here hold${S.duneUnread > 1 ? '' : 's'} dunes that couldn’t be read yet, so a balance can be higher than shown.</div>` : '') : S.duneErr ? fail(S.duneErr, 'The dunes held here') : wait('its dunes')),
    hist: () => (S.hist ? (S.hist.length ? `<div class="card"><table><tr><th>Transaction</th><th>Time</th><th class="num">Received</th><th class="num">Sent</th></tr>${S.hist.slice(0, S.shown.hist).map((r) => `<tr><td>${r.txid ? txLink(chain, r.txid) : ''}</td><td>${r.waiting ? '<span class="pill">waiting</span>' : when(r.time) || (r.height ? 'block ' + esc(r.height) : '')}</td><td class="num">${amount(r.received, S.dec)}</td><td class="num">${amount(r.sent, S.dec)}</td></tr>`).join('')}</table></div>` + more('hist', S.hist.length) : '<div class="sub">No transactions yet.</div>') : S.histErr ? fail(S.histErr, 'The history') : wait('its history')),
  };
  let drawn = '';
  const draw = () => {
    document.getElementById('ah').innerHTML = `<h1>${esc(a)}</h1><div class="sub chainline">${coin(chain)} Address on ${esc(chainName(chain))}${S.tag ? ' · <a href="/_/tag/' + esc(S.tag) + '">@' + esc(S.tag) + '</a>' : ''}</div>
      <div class="card"><div class="big">${S.bal != null ? amount(S.bal, S.dec) : S.balErr ? '—' : '…'} <small>${esc(S.unit)}</small></div><div class="sub">${S.txs != null ? Number(S.txs).toLocaleString() + ' transactions' : S.histErr ? 'the number of transactions couldn’t be read' : 'counting its transactions…'}</div>${S.bal == null && S.balErr ? fail(S.balErr, 'The balance') : ''}</div>`;
    document.getElementById('wt').innerHTML = [['nft', 'NFTs', S.nft && { length: S.nft.length + (S.items || []).length }, S.insErr], ['tok', t20, S.toks, S.tokErr || S.insErr], chain === 'doge' && ['dunes', 'Dunes', S.dunes, S.duneErr], ['names', 'Names', S.names, S.insErr], (chain === 'doge' || (S.maps || []).length) && ['maps', 'Maps', S.maps, S.mapErr], ['other', 'Other inscriptions', S.other, S.insErr], ['hist', 'History', S.hist && { length: S.txs != null ? S.txs : S.hist.length }, S.histErr]].filter(Boolean)
      .map(([k, n, l, e]) => `<button data-t="${k}" class="${S.tab === k ? 'on' : ''}">${n}${count(l, e)}</button>`).join('');
    // (The view is drawn again only when it changed: its pictures stay.)
    const v = views[S.tab]();
    if (v !== drawn) document.getElementById('wv').innerHTML = drawn = v;
    if (S.tab === 'maps') HOLDINGS.fillMaps(document.getElementById('wv'), chain, x);
    if (S.tab === 'nft') HOLDINGS.fillItems(document.getElementById('wv'), S.items || [], '');
  };
  $main.onclick = (e) => {
    const t = e.target.closest('[data-t]'), m = e.target.closest('[data-more]');
    if (t) S.tab = t.dataset.t; else if (m) S.shown[m.dataset.more] += m.dataset.more === 'hist' ? 500 : 60; else return;
    draw();
  };
  draw();

  await HOLDINGS.read(chain, a, S, { x, texts: (ids) => post('/_api/texts', { chain, ids }), dunes: () => post('/_api/dunes', { chain, address: a }) }, draw);
}

async function tx(chain, id) {
  document.title = 'Transaction ' + short(id, 6);
  let v;
  try { v = await x(chain, 'explorer.tx', { txid: id }); } catch (e) { $main.innerHTML = `<h1>Transaction</h1><div class="sub mono">${esc(id)}</div>` + fail(e); return; }
  const dec = v.decimals == null ? 8 : v.decimals, u = esc(v.unit || '');
  let h = `<h1>Transaction</h1><div class="sub mono">${esc(v.txid)}</div><div class="stats">
   <div class="stat"><div class="k">Block</div><div class="v">${v.height != null ? link('/_/block/' + chain + '/' + v.height, v.height) : 'waiting'}</div></div>
   <div class="stat"><div class="k">Confirmations</div><div class="v">${nm(v.confirmations || 0)}</div></div>
   <div class="stat"><div class="k">Fee</div><div class="v">${amount(v.fee, dec)} ${u}</div></div>
   <div class="stat"><div class="k">Time</div><div class="v" style="font-size:14px">${when(v.time)}</div></div></div>`;
  if (v.genesis) h += `<div class="notice">This transaction made an inscription: ${link('/_/inscription/' + (v.genesis.id || v.txid) + '?chain=' + chain, 'see it')}</div>`;
  h += `<h2>From</h2><div class="card"><table>${(v.inputs || []).map((i) => `<tr><td>${i.coinbase ? '<span class="pill">new coins</span>' : addrLink(chain, i.address)}${i.tag ? ' @' + esc(i.tag) : ''}</td><td class="num">${amount(i.value, dec)} ${u}</td></tr>`).join('') || '<tr><td>new coins (block reward)</td></tr>'}</table></div>`;
  h += `<h2>To</h2><div class="card"><table>${(v.outputs || []).map((o) => `<tr><td>${o.op_return ? '<span class="pill">data</span> ' + esc(o.text || o.data || '') : addrLink(chain, o.address)}${o.tag ? ' @' + esc(o.tag) : ''}${(o.inscriptions || []).length ? ' <span class="pill">' + nm(o.inscriptions.length) + ' inscription(s)</span>' : ''}</td><td class="num">${amount(o.value, dec)} ${u}</td><td>${o.spent_by ? txLink(chain, o.spent_by.txid || o.spent_by) : '<span class="pill">unspent</span>'}</td></tr>`).join('')}</table></div>`;
  $main.innerHTML = h;
}

async function block(chain, id) {
  document.title = 'Block ' + id;
  let v;
  try { v = await x(chain, 'explorer.block', { id: String(id) }); } catch (e) { $main.innerHTML = `<h1>Block ${esc(id)}</h1>` + fail(e); return; }
  const dec = v.decimals == null ? 8 : v.decimals;
  let h = `<h1>Block ${Number(v.height).toLocaleString()}</h1><div class="sub mono">${esc(v.hash)}</div>
  <div class="tabs">${v.prev ? `<a class="btn ghost" href="/_/block/${esc(chain)}/${Number(v.height) - 1}">← Previous</a>` : ''} ${v.next ? `<a class="btn ghost" href="/_/block/${esc(chain)}/${Number(v.height) + 1}">Next →</a>` : ''}</div>
  <div class="stats"><div class="stat"><div class="k">Time</div><div class="v" style="font-size:14px">${when(v.time)}</div></div><div class="stat"><div class="k">Transactions</div><div class="v">${nm(v.tx_count)}</div></div><div class="stat"><div class="k">Inscriptions</div><div class="v">${nm(v.inscriptions || 0)}</div></div><div class="stat"><div class="k">Size</div><div class="v">${Number(v.size).toLocaleString()} B</div></div></div>
  <h2>Transactions</h2><div class="card"><table><tr><th>Transaction</th><th class="num">In</th><th class="num">Out</th><th class="num">Value</th></tr>${(v.txs || []).map((t) => `<tr><td>${txLink(chain, t.txid)} ${t.coinbase ? '<span class="pill">reward</span>' : ''}${t.inscription ? ' <span class="pill">inscription</span>' : ''}</td><td class="num">${nm(t.inputs)}</td><td class="num">${nm(t.outputs)}</td><td class="num">${amount(t.out, dec)}</td></tr>`).join('')}</table></div>`;
  $main.innerHTML = h;
}

// An inscription: its content on the page's own background, with its details folded away above it (Details opens them
// at the top, so nobody has to scroll past a tall picture or page to find them).
async function inscription(id) {
  const chain = params.get('chain') || 'doge';
  document.body.classList.add('bare');
  document.title = 'Inscription ' + short(id, 6);
  $main.innerHTML = '<details id="det"><summary>Details</summary><div></div></details><div id="insc"><div class="loading">Reading the inscription from the mesh…</div></div>';
  const box = document.getElementById('insc'), det = document.querySelector('#det div');
  const info = x(chain, 'explorer.inscription', { id });
  // A mint of a launch: its collection item, drawn from the collection's sheet, above the mint's own text.
  info.then(async (v) => {
    if (!v || !v.item) return;
    const d = await HOLDINGS.itemSvg(v.item, '').catch(() => null);
    if (!d) return;
    const fig = make('div', { className: 'citem-page' });
    fig.innerHTML = d.svg + `<div class="sub">${esc([d.title, v.item.n != null ? '#' + Number(v.item.n).toLocaleString() : ''].filter(Boolean).join(' '))}${d.names.length ? ' · ' + esc(d.names.join(' · ')) : ''}</div>`;
    $main.insertBefore(fig, box);
  }, () => {});
  info.then((v) => {
    const rows = [['Id', v.id || id], ['Number', v.n != null ? '#' + Number(v.n).toLocaleString() : null], ['Type', v.content_type || v.ct], ['Owner', v.owner ? addrLink(chain, v.owner) + (v.owner_tag ? ' @' + esc(v.owner_tag) : '') : null], ['Made in', txLink(chain, String(v.id || id).slice(0, 64))], ['Block', v.h != null ? link('/_/block/' + chain + '/' + v.h, v.h) : null], ['Size', v.size != null ? Number(v.size).toLocaleString() + ' bytes' : null]];
    det.innerHTML = `<table>${rows.filter((r) => r[1] != null).map((r) => `<tr><th>${r[0]}</th><td class="mono">${String(r[1]).startsWith('<') ? r[1] : esc(r[1])}</td></tr>`).join('')}</table>`;
  }, (e) => { det.innerHTML = fail(e, 'The inscription’s details'); });
  // (By its number: the id comes with the details.)
  if (!/i\d+$/.test(id)) {
    try { id = (await info).id; } catch (e) { box.innerHTML = fail(e, 'An inscription by its number'); return; }
  }
  const src = '/content/' + id;
  const r = await fetch(src);
  if (!r.ok) { box.innerHTML = `<div class="error">This inscription couldn’t be loaded (${r.status === 404 ? 'no arcade on the mesh has it' : 'the arcades are busy: try again in a moment'}).</div>`; return; }
  const ct = (r.headers.get('Content-Type') || '').split(';')[0].trim().toLowerCase();
  const put = (el) => { box.innerHTML = ''; box.append(el); return el; };
  if (ct === 'text/html' || ct === 'application/xhtml+xml' || ct === 'image/svg+xml') {
    const key = await post('/_api/saves_pass', { id }).catch(() => null);
    const f = make('iframe', { src: src + '?on=dark&saves=' + (key || '') });
    f.setAttribute('sandbox', 'allow-scripts allow-pointer-lock allow-downloads');
    f.setAttribute('allow', 'fullscreen; autoplay');
    // See-through only when the frame's colour scheme is the page's own (web3.rs on_dark gives a page that names none a
    // dark one).
    const t = (await r.text()).toLowerCase();
    f.style.colorScheme = ct === 'text/html' && !/background|bgcolor|color-scheme/.test(t) || /color-scheme[^;>]{0,40}dark/.test(t) ? 'dark' : 'light';
    put(f);
  } else if (ct.startsWith('image/')) {
    const i = make('img', { alt: '' });
    // Small pixel art is drawn bigger, in whole steps, its pixels sharp.
    i.onload = () => {
      const k = Math.floor(Math.min((box.clientWidth - 48) / i.naturalWidth, (innerHeight - 160) / i.naturalHeight, 512 / Math.max(i.naturalWidth, i.naturalHeight)));
      if (k > 1) { i.style.width = i.naturalWidth * k + 'px'; i.classList.add('px'); }
    };
    i.src = URL.createObjectURL(await r.blob());
    put(i);
  } else if (ct.startsWith('video/') || ct.startsWith('audio/')) {
    put(make(ct.slice(0, 5), { controls: true, src: URL.createObjectURL(await r.blob()) }));
  } else if (ct.startsWith('model/')) {
    const el = put(make('div', { className: 'model' }));
    try {
      if (!window.MODEL) await new Promise((ok, no) => document.head.append(make('script', { src: '/_static/model.js', onload: ok, onerror: () => no(new Error('the 3D viewer didn’t load')) })));
      await MODEL.view(el, await r.arrayBuffer());
    } catch (e) { box.innerHTML = `<div class="error">${esc(e.message)}</div>`; }
  } else if (/^text\/|json|javascript|xml/.test(ct)) {
    put(make('pre', { textContent: await r.text() }));
  } else {
    const b = await r.blob();
    const a = make('a', { className: 'btn', textContent: `Download (${esc(ct || 'unknown type')}, ${b.size.toLocaleString()} bytes)`, href: URL.createObjectURL(b), download: id });
    put(a);
  }
}

async function tag(t) {
  document.title = '@' + t;
  let v;
  try { v = await x('', 'explorer.tag', { tag: t }); } catch (e) { $main.innerHTML = `<h1>@${esc(t)}</h1>` + fail(e); return; }
  const p = v.profile || {};
  let h = `<h1>@${esc(v.tag)}</h1><div class="sub">${esc(v.label || '')}${p.bio ? ' · ' + esc(p.bio) : ''}${p.url ? ' · ' + link(p.url, p.url) : ''}</div>
  <div class="card"><table><tr><th>Home</th><td>${addrLink(v.chain, v.home_address)} <span class="pill">${esc(v.chain)}</span></td></tr>${(v.addresses || []).map((a) => `<tr><th>Address</th><td>${addrLink(v.chain, a.address)}</td><td class="num">${amount(a.balance)} ${esc(v.unit || '')}</td></tr>`).join('')}</table></div>`;
  $main.innerHTML = h;
}

async function token(chain, tick) {
  document.title = '$' + tick;
  let v;
  try { v = await x(chain, 'explorer.token', { tick, n: 100 }); } catch (e) { $main.innerHTML = `<h1>$${esc(tick)}</h1>` + fail(e, 'Token pages'); return; }
  const t = v.token || v;
  let h = `<h1>$${esc(t.shown || t.tick || tick)}</h1><div class="sub">Token on ${esc(chain)}</div><div class="stats">
  <div class="stat"><div class="k">Supply</div><div class="v">${amount(t.supply || t.max, t.dec)}</div></div><div class="stat"><div class="k">Minted</div><div class="v">${amount(t.minted, t.dec)}</div></div>
  <div class="stat"><div class="k">Limit per mint</div><div class="v">${amount(t.lim, t.dec)}</div></div><div class="stat"><div class="k">Holders</div><div class="v">${v.total != null ? Number(v.total).toLocaleString() : '—'}</div></div></div>`;
  // Still minting: a way straight to the Inscribe page's mint, filled in (not where tokens need Taproot, not written here).
  let left = null;
  try { const sup = BigInt(t.supply || t.max || 0), mi = BigInt(t.minted || 0), lim = BigInt(t.lim || 0); if (sup > mi) left = lim > 0n ? (sup - mi + lim - 1n) / lim : 0n; } catch (e) { /* not readable */ }
  if (left != null && !/^(ltc|ltctest|btc|btctest)$/.test(chain)) h += `<div class="mintbar"><a class="btn mintbtn" href="/_/inscribe/tokens?chain=${encodeURIComponent(chain)}&tick=${encodeURIComponent(t.tick || tick)}">⛏ Mint $${esc(t.shown || t.tick || tick)}</a><span class="dim">${left > 0n ? `${left.toLocaleString()} mint${left === 1n ? '' : 's'} left` : 'the last bit is left'}${t.lim ? ` · ${amount(t.lim, t.dec)} a mint` : ''} · you review the cost before anything is sent</span></div>`;
  else if (left == null && t.minted != null) h += `<div class="mintbar"><span class="pill">Fully minted</span></div>`;
  if ((v.top || []).length) h += `<h2>Holders</h2><div class="card"><table>${v.top.map((r) => `<tr><td>${addrLink(chain, r.address || r.owner)}${r.tag ? ' @' + esc(r.tag) : ''}</td><td class="num">${amount(r.overall || r.balance, t.dec)}</td></tr>`).join('')}</table></div>`;
  $main.innerHTML = h;
}

// A name site's address on the arcade: /site/<chain>/<name>/<page> (Arcade's namesites route), on the chain given:
// the same name can be on any chain. .mesh names are the mesh's own and have none.
function sitePath(name, rest, chain) {
  const n = name.toLowerCase();
  return '/site/' + encodeURIComponent(n.endsWith('.mesh') ? '' : chain || '') + '/' + n + '/' + (rest || '');
}

async function search(chain, q) {
  try {
    const v = await x(chain, 'explorer.search', { q });
    // (A search looks on the other chains too when the one picked hasn't it: each find says its own.)
    const path = (r) => { const c = r.chain || chain, id = encodeURIComponent(r.id); return { name: sitePath(String(r.id), '', c), address: `/_/address/${c}/${id}`, tx: `/_/tx/${c}/${id}`, block: `/_/block/${c}/${id}`, inscription: `/_/inscription/${id}?chain=${c}`, token: `/_/token/${c}/${id}`, dune: `/_/dune/${c}/${id}`, collection: `/_/collection/${c}/${id}`, ltoken: `/_/ltoken/${c}/${id}`, linsc: `/_/app/${c}/${id}`, tag: '/_/tag/' + id }[r.kind]; };
    const to = path(v);
    if (to) { location.replace(to); return; }
    const found = v.items || [];
    $main.innerHTML = `<h1>Results for “${esc(q)}”</h1>` + (found.length ? `<div class="card"><table>${found.map((r) => `<tr><td>${path(r) ? link(path(r), r.label || r.id) : esc(r.label || r.id)}</td><td>${esc(r.what || r.kind)}</td><td class="dim">${esc(chainName(r.chain || chain))}</td></tr>`).join('')}</table></div>` : '<div class="card">Nothing found.</div>');
  } catch (e) {
    $main.innerHTML = `<h1>Nothing found for “${esc(q)}”</h1>` + fail(e, 'Search');
  }
}

const post = async (path, body) => {
  const r = await fetch(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }).then((r) => r.json());
  if (r.error) throw new Error(r.error);
  return r.result;
};
const CATS = { games: 'Games', apps: 'Apps', social: 'Social', 'node-modules': 'Node modules', themes: 'Themes' };
const catName = (c) => CATS[c] || c.split('-').map((w) => w[0].toUpperCase() + w.slice(1)).join(' ');

// The App Store: the apps of every chain, as Arcade V1 lists them. Each chain is asked on its own, so a slow one
// doesn't hold up the others.
async function store() {
  document.title = 'App Store · Arcade';
  // (The chains Arcade's apps are on first.)
  const first = ['arctest', 'peptest', 'pep', 'doge'];
  const keys = [...first, ...ARC.CHAINS.map((c) => c.key).filter((k) => !first.includes(k))];
  const S = { apps: [], left: new Set(keys), tip: {}, by: {}, chain: '', cat: params.get('cat') || '', q: '', hidden: new Set() };
  $main.innerHTML = '<h1>App Store</h1><div class="sub" id="ss"></div><input id="sq" class="find" placeholder="Find an app" spellcheck="false"><div class="tabs" id="sc"></div><div class="tabs" id="sk"></div><div class="grid apps" id="sg"></div><div id="sn"></div>';
  const $ = (i) => document.getElementById(i);
  // (Only what Arcade V1 lists: not what its publisher deleted, nor a look-alike of an earlier app on any chain.)
  const shown = () => S.apps.filter((a) => !S.hidden.has(a.id));
  const hide = async () => { S.hidden = new Set(await post('/_api/apps_hidden', {})); draw(); };
  const pills = (el, all, rows, on, set) => {
    el.innerHTML = [['', all, shown().length], ...rows].map(([k, n, c]) => `<button data-k="${esc(k)}" class="${on === k ? 'on' : ''}">${k && el === $('sc') ? coin(k) + ' ' : ''}${esc(n)} (${c})</button>`).join('');
    el.querySelectorAll('button').forEach((b) => (b.onclick = () => { set(b.dataset.k); draw(); }));
  };
  const count = (f) => { const m = new Map(); shown().forEach((a) => m.set(f(a), (m.get(f(a)) || 0) + 1)); return [...m]; };
  const draw = () => {
    const q = S.q.toLowerCase();
    const list = shown().filter((a) => (!S.chain || a.chain === S.chain) && (!S.cat || a.card.category === S.cat) && (!q || [a.card.name, a.card.description, a.card.genre, a.card.category, S.by[a.creator] || ''].join(' ').toLowerCase().includes(q)));
    // Newest first: each chain's blocks behind its tip, at its own pace.
    list.sort((a, b) => a.age - b.age || a.card.name.localeCompare(b.card.name));
    $('ss').textContent = `${shown().length} apps inscribed on chain${S.left.size ? ' · still asking ' + S.left.size + ' chains…' : ', from every chain'} · each opens in a new tab`;
    pills($('sc'), 'All chains', count((a) => a.chain).map(([k, n]) => [k, chainName(k), n]), S.chain, (k) => (S.chain = k));
    pills($('sk'), 'Everything', count((a) => a.card.category).map(([k, n]) => [k, catName(k), n]), S.cat, (k) => (S.cat = k));
    // (A card already there is kept, so its picture isn't asked for again.)
    const old = new Map([...$('sg').children].map((e) => [e.dataset.id, e]));
    $('sg').replaceChildren(...list.map((a) => {
      let e = old.get(a.id);
      if (!e) {
        e = document.createElement('a');
        e.className = 'card app';
        e.dataset.id = a.id;
        e.href = `/_/app/${a.chain}/${a.txid}`;
        e.innerHTML = `<div class="cover">${a.card.cover ? `<img loading="lazy" alt="" src="/app/${esc(a.chain)}/${esc(a.card.cover)}">` : `<span>${esc(a.card.name[0])}</span>`}</div><div class="t">${esc(a.card.name)}${a.card.version ? ` <small>${esc(a.card.version)}</small>` : ''}</div><div class="by"></div><div class="d">${esc(a.card.description.slice(0, 140))}</div><div class="on">${coin(a.chain)} ${esc(chainName(a.chain))}</div>`;
        const im = e.querySelector('img');
        if (a.card.cover) im.onerror = () => { im.replaceWith(Object.assign(document.createElement('span'), { textContent: a.card.name[0] })); };
        e.onclick = (ev) => { ev.preventDefault(); openTab(e.getAttribute('href')); };
        // A theme is worn by the browser (theme.rs): it reads and checks it itself, and says how that went.
        if (a.card.category === 'themes') {
          const b = make('button', { className: 'wear', textContent: 'Use in browser' });
          b.onclick = (ev) => { ev.preventDefault(); ev.stopPropagation(); askBrowser('theme', `${a.chain}/${a.txid}`); };
          e.append(b);
        }
      }
      e.querySelector('.by').textContent = (S.by[a.creator] ? 'by @' + S.by[a.creator] : 'by ' + short(a.creator, 6));
      return e;
    }));
    $('sn').innerHTML = (!list.length && !S.left.size ? '<div class="sub">No apps found.</div>' : '') + (S.err && !S.left.size && !S.apps.length ? fail(S.err, 'The App Store') : '');
  };
  $('sq').oninput = () => { S.q = $('sq').value.trim(); draw(); };
  draw();
  const one = async (k) => {
    try {
      const apps = await post('/_api/apps', { chain: k });
      const tip = apps.length ? Number((await x(k, 'explorer.summary', {}).catch(() => ({}))).height) || Math.max(...apps.map((a) => a.height)) : 0;
      const pace = { doge: 1, dogetest: 1, pep: 1, peptest: 1, arctest: 1, arc: 1, dgb: 0.25, dgbtest: 0.25, btc: 10, btctest: 10, ltc: 2.5, ltctest: 2.5 }[k] || 1;
      return apps.map((a) => ({ ...a, age: (tip - a.height) * pace }));
    } catch (e) { S.err = e; return []; } finally { S.left.delete(k); }
  };
  // (The chains most apps are on are shown together: a look-alike is known only beside the app it looks like.)
  const add = async (apps) => { S.apps.push(...apps); await hide(); };
  const asked = keys.map(one);
  const main = Promise.all(asked.slice(0, first.length)).then((l) => add(l.flat()));
  await Promise.all([main, ...asked.slice(first.length).map((p) => p.then(async (l) => { await main; await add(l); }))]);
  // What its publisher deleted isn't listed.
  for (const k of new Set(S.apps.map((a) => a.chain))) {
    post('/_api/apps_deleted', { chain: k }).then((ids) => { if (ids.length) return hide(); }).catch(() => {});
  }
  // Who published them: one question a publisher.
  for (const a of S.apps) {
    if (a.creator in S.by) continue;
    S.by[a.creator] = '';
    x(a.chain, 'explorer.ledger_inscription', { id: a.txid }).then((v) => { if (v.creator_tag) { S.by[a.creator] = v.creator_tag; draw(); } }, () => {});
  }
}

// Code on ARCADE: every repository, then one of them (its branches, folders and files, and a whole branch as a ZIP).
// The browser reads and checks the packs itself (git.rs).
const git = async (q) => {
  const r = await fetch('/_api/git', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(q) });
  if (!(r.headers.get('Content-Type') || '').includes('json')) return r.blob();
  const j = await r.json();
  if (j.error) throw new Error(j.error);
  return j.result;
};
const codeUrl = (name, ref, path) => {
  const q = new URLSearchParams();
  if (ref) q.set('ref', ref);
  if (path) q.set('path', path);
  return `/_/code/${name.split('/').map(encodeURIComponent).join('/').replace(/%40/g, '@')}${[...q].length ? '?' + q : ''}`;
};
function saveBlob(b, name) {
  const a = make('a', { href: URL.createObjectURL(b), download: name });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60000);
}

async function repos() {
  document.title = 'Code · Arcade';
  $main.innerHTML = '<h1>Code</h1><div class="sub" id="gs">Asking the mesh…</div><input id="gq" class="find" placeholder="Find a repository" spellcheck="false"><div id="gl"></div>';
  const all = ((await x('arctest', 'explorer.arc_ledger', { op: 'repos', args: {} })).repos || []).sort((a, b) => a.repo.localeCompare(b.repo));
  const draw = () => {
    const q = document.getElementById('gq').value.trim().toLowerCase();
    const list = all.filter((r) => r.repo.toLowerCase().includes(q));
    document.getElementById('gs').textContent = `${all.length} repositories on the ARCADE chain`;
    document.getElementById('gl').innerHTML = list.length ? `<table><tr><th>Repository</th><th>Pushes</th></tr>${list.map((r) => `<tr><td>${link(codeUrl(r.repo), r.repo)}${r.fork ? ` <span class="pill">copy of ${esc(r.fork)}</span>` : ''}</td><td>${Number(r.pushes || 0).toLocaleString()}</td></tr>`).join('')}</table>` : '<div class="sub">No repository of that name.</div>';
  };
  document.getElementById('gq').oninput = draw;
  draw();
}

async function repo(name) {
  document.title = `${name} · Code`;
  const want = params.get('ref') || '', path = (params.get('path') || '').replace(/^\/+|\/+$/g, '');
  $main.innerHTML = `<h1>${link(codeUrl(name), name)}</h1><div class="sub" id="gs">Reading the repository from the mesh…</div>`;
  const $s = document.getElementById('gs');
  let v;
  try { v = await git({ op: 'folder', repo: name, ref: want, path }); } catch (e) { $s.outerHTML = fail(e); return; }
  const nice = (r) => r.replace(/^refs\/(heads|tags)\//, '');
  const ref = v.ref === v.head ? '' : v.ref;
  $s.innerHTML = `${esc(v.commit.message)} <span class="dim">· ${esc(v.commit.by)} · ${when(v.commit.time)} · ${esc(v.commit.id.slice(0, 10))}</span>`;
  const bar = make('div', { className: 'gbar' });
  const sel = make('select', { title: 'Branch or tag' });
  sel.append(...(v.refs.includes(v.ref) ? v.refs : [v.ref, ...v.refs]).map((r) => make('option', { value: r, textContent: (r.startsWith('refs/tags/') ? 'tag ' : '') + nice(r), selected: r === v.ref })));
  sel.onchange = () => { location.href = codeUrl(name, sel.value); };
  const zip = make('button', { className: 'btn', textContent: 'Download ZIP' });
  zip.onclick = async () => {
    zip.disabled = true;
    const job = String(Math.random()).slice(2);
    let on = true;
    (async () => { while (on) {
      const s = await git({ op: 'step', job }).catch(() => null);
      if (on) zip.textContent = !s ? 'Reading…' : s.packs ? `Fetching, ${s.packs} part${s.packs === 1 ? '' : 's'} to go` : `Packing ${s.done} of ${s.files} files`;
      await new Promise((r) => setTimeout(r, 700));
    } })();
    try {
      saveBlob(await git({ op: 'zip', repo: name, ref: v.ref, job }), `${name.split('/').pop()}-${nice(v.ref)}`.replace(/[^\w.-]/g, '_') + '.zip');
      zip.textContent = 'Saved to Downloads';
    } catch (e) { zip.textContent = 'Download ZIP'; bar.insertAdjacentHTML('afterend', fail(e)); }
    on = false;
    zip.disabled = false;
  };
  const ups = path.split('/').filter(Boolean);
  bar.append(sel, make('span', { className: 'gpath', innerHTML: [link(codeUrl(name, ref), name.split('/').pop()), ...ups.map((p, i) => (i === ups.length - 1 ? esc(p) : link(codeUrl(name, ref, ups.slice(0, i + 1).join('/')), p)))].join(' / ') }), zip);
  $main.append(bar);
  if (!v.dir) return showFile(path, await git({ op: 'file', repo: name, ref: v.ref, path }));
  const at = (n) => (path ? path + '/' : '') + n;
  const rows = [...v.entries].sort((a, b) => (b.kind === 'dir') - (a.kind === 'dir') || a.name.localeCompare(b.name));
  $main.insertAdjacentHTML('beforeend', `<table class="gfiles">${ups.length ? `<tr><td>${link(codeUrl(name, ref, ups.slice(0, -1).join('/')), '..')}</td></tr>` : ''}${rows.map((e) => `<tr><td>${e.kind === 'module' ? esc(e.name) + ' <span class="pill">another repository</span>' : link(codeUrl(name, ref, at(e.name)), e.name + (e.kind === 'dir' ? '/' : ''))}</td></tr>`).join('')}</table>`);
  const read = rows.find((e) => e.kind === 'file' && /^readme(\.(md|txt))?$/i.test(e.name));
  if (read) showFile(at(read.name), await git({ op: 'file', repo: name, ref: v.ref, path: at(read.name) }));
}

/** A file's text with its lines numbered, its picture, or only its download. Never run or drawn as a page. */
async function showFile(path, b) {
  const file = path.split('/').pop();
  const head = make('div', { className: 'gbar' });
  head.append(make('b', { textContent: file }), make('span', { className: 'gpath dim', textContent: `${b.size.toLocaleString()} bytes` }), make('button', { className: 'btn', textContent: 'Download file', onclick: () => saveBlob(b, file) }));
  $main.append(head);
  const pic = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', webp: 'image/webp', ico: 'image/x-icon' }[((file.match(/\.(\w+)$/) || [])[1] || '').toLowerCase()];
  if (pic) return $main.append(make('img', { className: 'gpic', alt: file, src: URL.createObjectURL(new Blob([b], { type: pic })) }));
  if (b.size > 2e6) return $main.append(make('div', { className: 'sub', textContent: 'Too long to show here: download it to read it.' }));
  let text = '\0';
  try { text = new TextDecoder('utf-8', { fatal: true }).decode(await b.arrayBuffer()); } catch (e) { /* not text */ }
  if (text.includes('\0')) return $main.append(make('div', { className: 'sub', textContent: 'Not a text file: download it to open it.' }));
  const box = make('div', { className: 'gcode' });
  box.append(make('pre', { className: 'gn', textContent: text.replace(/\n$/, '').split('\n').map((_, i) => i + 1).join('\n') }), make('pre', { textContent: text }));
  $main.append(box);
}

// An app, full size, in a frame of its own; this page around it is the arcade window the app talks to (Arcade's page
// scripts, /r/*.js, ask their parent): its saves are kept on this computer and its files go to Downloads. Rooms,
// services, posts and payments need an arcade of one's own: those questions are answered with a plain no at once.
async function app(chain, txid) {
  document.body.classList.add('bare', 'solo');
  document.title = 'App · ' + chainName(chain);
  $main.innerHTML = '<div class="loading">Opening the app…</div>';
  let a = null;
  try { a = await post('/_api/app', { chain, txid }); } catch (e) { /* not listed: its page still opens */ }
  const name = a ? a.card.name : 'This app', id = a ? a.id : chain + ':' + txid;
  if (a) {
    document.title = name;
    if (a.card.cover) document.getElementById('icon').href = `/app/${chain}/${a.card.cover}`;
  }
  let items = await post('/_api/saves', { id }).catch(() => ({})), keeping = Promise.resolve(), maySave = null;
  const keep = () => (keeping = keeping.catch(() => {}).then(() => post('/_api/saves', { id, items })));
  const cant = (what) => { throw new Error(`${what} in Arcade Browser yet: open this app in Arcade V1 for that`); };
  const host = {
    storage: async (m) => {
      const key = String(m.key);
      if (m.op === 'set') { items = { ...items, [key]: String(m.value) }; await keep(); }
      else if (m.op === 'remove') { items = { ...items }; delete items[key]; await keep(); }
      else if (m.op === 'clear') { items = {}; await keep(); }
      else if (m.op === 'history') return { history: {} };
      return { items };
    },
    app: async () => ({ state: 'open', timeout: null, closesAt: null, inShell: true, card: null }),
    files: async (m) => {
      if (!(m.data instanceof ArrayBuffer) || !m.data.byteLength) throw new Error('nothing to save');
      if (maySave === null) maySave = confirm(`Let ${name} save files to your Downloads folder?`);
      if (!maySave) throw new Error('declined');
      const l = document.createElement('a');
      l.download = String(m.name || 'file').replace(/[\\/:*?"<>|\x00-\x1f]/g, '_').slice(0, 120);
      l.href = URL.createObjectURL(new Blob([m.data]));
      l.click();
      setTimeout(() => URL.revokeObjectURL(l.href), 60000);
      return { saved: l.download };
    },
    apps: async (m) => {
      const [c, by] = String(m.id).split(':');
      const b = by && ARC.of(c) && (await post('/_api/apps', { chain: c })).find((v) => v.id === m.id);
      if (!b) throw new Error('the App Store doesn’t list that app');
      if (!confirm(`${name} wants to open ${b.card.name}. Open it?`)) throw new Error('declined');
      // (An app's tab can't ask the browser frame: a new window opens as a tab beside it.)
      window.open(`/_/app/${b.chain}/${b.txid}`, '_blank');
      return { opened: b.id, title: b.card.name };
    },
    realtime: async () => cant('Playing and talking with others isn’t there'),
    svc: async (m) => (m.op === 'offers' ? { offers: [] } : cant('Services of other arcades aren’t there')),
    theme: async () => { throw new Error('no theme'); },
  };
  const f = document.createElement('iframe');
  f.setAttribute('sandbox', 'allow-scripts allow-popups allow-pointer-lock allow-downloads');
  f.setAttribute('allow', 'fullscreen; autoplay; gamepad; clipboard-write');
  f.title = name;
  window.addEventListener('message', async (e) => {
    const m = e.data;
    if (e.source !== f.contentWindow || !m || typeof m !== 'object' || typeof m.arcade !== 'string' || m.seq == null) return;
    let r;
    try {
      const h = Object.prototype.hasOwnProperty.call(host, m.arcade) ? host[m.arcade] : () => cant('That isn’t there');
      r = { ok: true, ...(await h(m)) };
    } catch (err) { r = { ok: false, error: String(err && err.message || err) }; }
    e.source.postMessage({ ...r, arcade: m.arcade, seq: m.seq }, '*');
  });
  const src = `/app/${chain}/${a ? a.opens : txid}`;
  $main.innerHTML = '<div id="insc"><div class="loadbox"></div></div>';
  // (The app goes in its frame once all its pieces are here.)
  const at = document.getElementById('insc');
  loadPieces(at.firstChild, src, name, () => { f.src = src; at.replaceChildren(f); }, true);
  f.onload = () => f.focus();
}

// ---------------------------------------------------------------- start

(async function main() {
  (function link() { status().then((s) => {
    const el = document.getElementById('link');
    if (s.state !== 'linked') setTimeout(link, 3000);
    if (!s.state) return;
    el.className = 'link ' + (s.state !== 'linked' ? 'off' : s.local ? 'ok' : 'far');
    el.textContent = s.state === 'linked' ? (s.local ? 'Your arcade' : 'Mesh: an arcade' + (s.node_version ? ' · Arcade ' + s.node_version : '')) : 'Connecting to the mesh…';
  }); })();
  const [p0, p1, p2, p3] = parts;
  // The tab's icon: the page's chain.
  document.getElementById('icon').href = coinPic(ARC.ofUrl(location.href) || (!p0 ? homeChain() : ''));
  try {
    if (!p0) return await home();
    if (p0 !== '_') return;
    switch (p1) {
      case 'address': return await address(p2, p3);
      case 'tx': return await tx(p2, p3);
      case 'block': return await block(p2, p3);
      case 'inscription': return await inscription(p2);
      case 'tag': return await tag(p2);
      case 'token': return await token(p2, p3);
      case 'search': return await search(p2, p3);
      case 'collection': return await EXPLORE.collection(p2, p3);
      case 'dune': return await EXPLORE.dune(p2, p3);
      case 'ltoken': return await EXPLORE.ledgerToken(p2, p3);
      case 'inscribe': return await INSCRIBE.page(p2);
      case 'store': return await store();
      case 'code': return await (p2 ? repo(parts.slice(2).join('/')) : repos());
      case 'app': return await app(p2, p3);
      default: $main.innerHTML = '<h1>Not found</h1>';
    }
  } catch (e) {
    $main.innerHTML = fail(e);
  }
})();
