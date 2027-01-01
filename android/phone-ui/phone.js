// The frame on a phone: what is laid out or worked otherwise than on a computer (ui/app.js and its parts do the rest).
'use strict';
const ICON = {
  back: '<path d="M15 5l-7 7 7 7"/>', fwd: '<path d="M9 5l7 7-7 7"/>', up: '<path d="M6 15l6-6 6 6"/>', down: '<path d="M6 9l6 6 6-6"/>',
  x: '<path d="M6 6l12 12M18 6L6 18"/>', reload: '<path d="M20 11a8 8 0 1 0-2.3 6.3M20 4v7h-7"/>', more: '<path d="M4 7h16M4 12h16M4 17h16"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/>', lock: '<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>',
  warn: '<path d="M12 4l9 16H3zM12 10v4M12 17v.1"/>', chain: '<path d="M10 14a4 4 0 0 0 6 .4l3-3a4 4 0 0 0-6-6l-1 1M14 10a4 4 0 0 0-6-.4l-3 3a4 4 0 0 0 6 6l1-1"/>',
  pen: '<path d="M4 20l1-5L16 4l4 4L9 19zM14 6l4 4"/>', apps: '<rect x="4" y="4" width="6" height="6" rx="1.5"/><rect x="14" y="4" width="6" height="6" rx="1.5"/><rect x="4" y="14" width="6" height="6" rx="1.5"/><rect x="14" y="14" width="6" height="6" rx="1.5"/>',
  chat: '<path d="M4 5h16v11H10l-4 4v-4H4z"/>', wallet: '<path d="M4 7h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zM4 7l11-3v3M16 13.5h.1"/>', star: '<path d="M12 4l2.5 5.2 5.6.7-4.1 3.9 1 5.6-5-2.7-5 2.7 1-5.6L3.900 9.900l5.600-.7z"/>',
  share: '<circle cx="6" cy="12" r="2.500"/><circle cx="17" cy="6" r="2.500"/><circle cx="17" cy="18" r="2.500"/><path d="M8.300 11l6.500-3.800M8.300 13l6.500 3.800"/>', find: '<circle cx="11" cy="11" r="6"/><path d="M16 16l4 4"/>',
  clock: '<circle cx="12" cy="12" r="8.500"/><path d="M12 7v5l3.500 2"/>', down2: '<path d="M12 4v11M7 11l5 5 5-5M5 20h14"/>', gear: '<circle cx="12" cy="12" r="3"/><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.600 5.600l2.200 2.200M16.200 16.200l2.200 2.200M5.600 18.400l2.200-2.200M16.200 7.800l2.200-2.200"/>',
  plus: '<path d="M12 5v14M5 12h14"/>', mask: '<path d="M3 9c3-2 15-2 18 0 0 5-2 8-5 8-2 0-3-2-4-2s-2 2-4 2c-3 0-5-3-5-8zM8 11.500h1.500M14.500 11.500H16"/>', user: '<circle cx="12" cy="8" r="4"/><path d="M4.500 20c1-5 14-5 15 0"/>',
  text: '<path d="M4 7V5h11v2M9.500 5v14M15 13v-1.500h6V13M18 11.500V19"/>', desk: '<rect x="3" y="5" width="18" height="11" rx="1.500"/><path d="M9 20h6"/>', save: '<path d="M6 3h9l4 4v14H6zM9 13h7M9 17h7"/>', file: '<path d="M4 6h6l2 2h8v11H4z"/>', print: '<path d="M7 8V4h10v4M7 17H4V8h16v9h-3M7 14h10v6H7z"/>', help: '<circle cx="12" cy="12" r="9"/><path d="M9.500 9.500a2.500 2.500 0 1 1 3.500 2.300c-.7.3-1 .8-1 1.700M12 16.800v.1"/>', copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V4H4v12h4"/>', image: '<rect x="4" y="5" width="16" height="14" rx="2"/><path d="M4 16l5-5 4 4 3-3 4 4"/>',
};
const ic = (k) => `<svg class="i" viewBox="0 0 24 24">${ICON[k]}</svg>`;
for (const [id, k] of [['back', 'back'], ['fwd', 'fwd'], ['menubtn', 'more'], ['netbtn', 'globe'], ['sideclose', 'x'], ['urlclear', 'x'], ['urlcopy', 'copy'], ['findprev', 'up'], ['findnext', 'down'], ['findclose', 'x']]) $(id).innerHTML = ic(k);
$('home').innerHTML = '<img src="logo.png" alt="">';
document.querySelectorAll('i[data-i]').forEach((i) => { i.innerHTML = ic(i.dataset.i); });

// ---------------------------------------------------------------- the layout: the page is between the two bars

let typing = false, keys = false;
layout = function () {
  const top = $('frame').getBoundingClientRect().height, bottom = keys ? 0 : $('dock').offsetHeight + $('dev').offsetHeight;
  const only = !S.side && S.approvals.length > 0;
  $('side').hidden = !S.side && !only;
  $('side').classList.toggle('ask', only);
  fullAsk(only);
  $('page').style.top = top + 'px';
  const t = cur();
  $('start').hidden = !(t && !t.label && !t.url);
  // (The page stays as it is while an address is typed: only the frame grows over it.)
  const key = top + ',' + bottom;
  if (!typing && key !== lastLayout) { lastLayout = key; invoke('layout', { top, bottom }).catch(() => {}); }
  covers();
};
// A page full screen (a game's own button): a wallet request shows over the top of it, and the page stays full screen.
let phoneFull = false, wasFullAsk = false;
function fullAsk(only) {
  const on = phoneFull && !!only;
  document.body.classList.toggle('fullask', on);
  if (on !== wasFullAsk) { wasFullAsk = on; invoke('phone_fullask', { on }).catch(() => {}); }
}
window.__TAURI__.event.listen('phone-full', ({ payload }) => { phoneFull = !!payload; wasFullAsk = false; layout(); });
/** Whether something of the frame's is open over the page (then every touch is the frame's). */
let wasOver = null, wasSecret = null;
function covers() {
  const drawer = ['menu', 'chains', 'held'].some((id) => !$(id).hidden);
  const ask = !$('side').hidden && $('side').classList.contains('ask');
  // (Only when it changes: setting it again would be heard by the watcher below, for ever.)
  if ($('scrim').hidden !== (!drawer && !ask)) $('scrim').hidden = !drawer && !ask;
  const over = drawer || typing || !$('side').hidden || !$('switcher').hidden || !$('suggest').hidden || !$('start').hidden;
  if (over !== wasOver) { wasOver = over; invoke('phone_over', { on: over }); }
  // The wallet's words, shown or typed: no screenshots meanwhile.
  const secret = !!(walletView.words || (S.side === 'wallet' && $('w_words')));
  if (secret !== wasSecret) { wasSecret = secret; invoke('phone_secret', { on: secret }); }
}
new MutationObserver(covers).observe(document.body, { subtree: true, attributes: true, attributeFilter: ['hidden'] });
$('scrim').onclick = () => { if (S.pop) closePop(); };

const NAV = {};
const deskRender = render;
render = function () {
  deskRender();
  const t = cur();
  document.body.classList.toggle('private', !!(t && t.priv));
  $('reload').innerHTML = ic(t && t.loading ? 'x' : 'reload');
  $('reload').hidden = !(t && t.url) || typing;
  $('star').innerHTML = ic('star');
  $('star').hidden = $('reload').hidden;
  $('star').setAttribute('aria-label', $('star').classList.contains('on') ? 'Remove from favourites' : 'Add to favourites');
  const lock = $('lock');
  lock.innerHTML = !t || !t.url || lock.className === 'w3' ? '' : lock.className === 'https' ? ic('lock') : ic('warn');
  lock.hidden = !lock.innerHTML;
  // (The address is short when it isn't being typed: the site, not the whole line.)
  if (document.activeElement !== $('url') && t && t.url) $('url').value = /^https?:/.test(t.url) && !t.url.startsWith(W3) ? siteName(t.url) : barText(t);
  w3pre();
  $('url').placeholder = t && t.mode === 'web3' ? `A name, @name, address or txid on ${chainOf(t.chain).name}` : 'Search or type an address';
  const n = NAV[t && t.label] || {};
  $('back').classList.toggle('off', !n.back);
  $('fwd').classList.toggle('off', !n.forward);
  if ($('tabcount').textContent !== String(S.tabs.length)) {
    $('tabcount').textContent = S.tabs.length;
    $('tabcount').classList.remove('bump'); void $('tabcount').offsetWidth; $('tabcount').classList.add('bump');
  }
  // The profile picture once read (app.js myFace), else the first letter of the @name.
  const face = S.wallet.tag && typeof MYFACE !== 'undefined' && MYFACE.url ? `<img class="wbface" src="${esc(MYFACE.url)}" alt="">` : S.wallet.tag ? esc(S.wallet.tag[0].toUpperCase()) : ic('wallet');
  if ($('walletface').dataset.was !== face) { $('walletface').innerHTML = face; $('walletface').dataset.was = face; }
  if (!t || !t.loading) $('progress').classList.remove('on');
  if (!$('switcher').hidden) cards();
  layout();
};
listen('phone-nav', ({ payload: p }) => { NAV[p.tab] = p; render(); });
listen('phone-progress', ({ payload: p }) => {
  const t = cur();
  if (!t || t.label !== p.tab) return;
  $('progress').classList.toggle('on', p.p < 100);
  $('progress').style.transform = `scaleX(${p.p / 100})`;
});
listen('phone-keys', ({ payload: on }) => {
  const was = keys;
  keys = on;
  document.body.classList.toggle('keys', on);
  // (The phone's own button put the keyboard away: the address is done with. Not when it wasn't up: it is told "off" too
  // while it is still coming, and all along with a real keyboard, and the address closed as soon as it was pressed.)
  if (was && !on && typing) $('url').blur();
  layout();
});

// The address: typed over the whole line, with the world it is for under it.
$('url').onfocus = () => {
  typing = true;
  document.body.classList.add('typing');
  const t = cur();
  $('url').value = barText(t);
  w3pre();
  $('urlclear').hidden = $('urlcopy').hidden = !$('url').value;
  setTimeout(() => $('url').select(), 30);
  render();
};
$('url').addEventListener('blur', () => setTimeout(() => {
  if (document.activeElement === $('url')) return;
  typing = false;
  document.body.classList.remove('typing');
  $('urlclear').hidden = $('urlcopy').hidden = true;
  render();
}, 120));
$('url').addEventListener('input', () => { $('urlclear').hidden = $('urlcopy').hidden = !$('url').value; });
// (A press on these must not take the keyboard from the address.)
for (const id of ['urlclear', 'urlcopy', 'typing', 'suggest']) $(id).addEventListener('mousedown', (e) => e.preventDefault());
$('urlclear').onclick = () => { $('url').value = ''; $('urlclear').hidden = $('urlcopy').hidden = true; $('url').focus(); };
// (A long press on the address gives Android's own menu with no Copy: the selection is gone by then. This always copies
// what the bar shows, doge/heimdall.doge for a name, the whole link for a website.)
$('urlcopy').onclick = () => {
  const words = $('url').value.trim();
  if (!words) return;
  navigator.clipboard.writeText(words).then(() => toast('Copied: ' + words.slice(0, 60)), () => toast("Couldn't copy"));
};
$('page').addEventListener('pointerdown', (e) => { if (typing && e.target !== $('startq')) $('url').blur(); });

// ---------------------------------------------------------------- drawers

openPop = function (id, anchor, html) {
  closePop();
  document.activeElement && document.activeElement.blur && document.activeElement.blur();
  $(id).innerHTML = html;
  $(id).hidden = false;
  $(id).scrollTop = 0;
  S.pop = id;
};
// A drawer pulled down closes.
for (const id of ['menu', 'chains', 'held']) {
  const el = $(id);
  let y = null;
  el.addEventListener('touchstart', (e) => { y = el.scrollTop <= 0 ? e.touches[0].clientY : null; }, { passive: true });
  el.addEventListener('touchmove', (e) => { if (y === null) return; const d = e.touches[0].clientY - y; el.style.transform = d > 8 ? `translateY(${d - 8}px)` : ''; }, { passive: true });
  el.addEventListener('touchend', (e) => { if (y === null) return; const d = e.changedTouches[0].clientY - y; el.style.transform = ''; y = null; if (d > 90) closePop(); });
}

menu = function () {
  const t = cur(), on = !!(t && t.label), fav = on && S.favs.some((f) => sameFav(f.url, t.url)), z = (t && t.zoom) || 1, un = unreadAll();
  const row = (p, i, text, more) => `<button data-p="${p}">${ic(i)}${text}${more ? `<span class="sw">${more}</span>` : ''}</button>`;
  const tile = (attr, i, text, n) => `<button ${attr}><i>${ic(i)}</i>${text}${n ? `<b class="mn">${n}</b>` : ''}</button>`;
  openPop('menu', null, `
    ${on ? `<div class="mtop"><button data-p="star" class="${fav ? 'on' : ''}">${ic('star')}${fav ? 'Favourite' : 'Add favourite'}</button><button data-p="share">${ic('share')}Share</button><button data-p="find">${ic('find')}Find</button><button data-p="reload">${ic('reload')}Reload</button></div>` : ''}
    <div class="mgrid">
      ${tile('data-p="new"', 'plus', 'New tab')}${tile('data-p="private"', 'mask', 'Private tab')}${tile('data-p="inscribe"', 'pen', 'Inscribe')}${tile('data-p="store"', 'apps', 'App Store')}
      ${tile('data-p="wallet"', 'wallet', 'Wallet')}${tile('data-p="messages"', 'chat', 'Messages', un)}${tile('data-p="profile"', 'user', 'Profile')}${tile('data-p="favs"', 'star', 'Favourites')}
      ${tile('data-p="history"', 'clock', 'History')}${tile('data-p="downloads"', 'down2', 'Downloads')}${tile('data-p="sites"', 'chain', 'Connected sites')}${tile('data-p="saves"', 'star', 'Saved games')}${tile('data-p="settings"', 'gear', 'Settings')}
    </div>
    <div class="mlist">
      ${on ? `<div class="row" style="padding:4px 10px">${ic('text')}<span class="grow" style="margin-left:6px;font-size:15px">Text size</span><button data-p="zout" style="width:52px;justify-content:center;font-size:20px">−</button><span class="muted" style="width:44px;text-align:center">${Math.round(z * 100)}%</span><button data-p="zin" style="width:52px;justify-content:center;font-size:20px">+</button></div>
      ${row('desktop', 'desk', 'Desktop site', t.desktop ? 'on' : 'off')}${row('save', 'save', 'Save page')}${row('print', 'print', 'Print or save as PDF')}${row('dev', 'code', 'Developer view', $('dev').hidden ? 'off' : 'on')}` : ''}
      ${row('open', 'file', 'Open a file')}${row('testpage', 'code', 'Open as on-chain page (test)')}${row('welcome', 'help', 'Welcome &amp; help')}
    </div>`);
};
const walletPage = (tab) => { walletView.tab = tab; walletView.row = null; if (S.side !== 'wallet') return openSide('wallet'); renderSide(); refreshWallet(); };
const PMENU = {
  star: () => { toggleFav(); }, share: () => { const t = cur(); invoke('phone_share', { text: t.url.startsWith(W3) ? shown(t.url) : t.url }); },
  find: () => openFind(), reload: () => tabAct('reload'), new: () => newTab(), private: () => newTab(null, { priv: true }),
  inscribe: () => openInscribe(), store: () => { if (cur() && cur().url) newTab(W3 + '/_/store', { mode: 'web3' }); else { setMode('web3'); go(W3 + '/_/store'); } },
  wallet: () => walletPage('wallet'), messages: () => walletPage('messages'), profile: () => walletPage('profile'),
  favs: () => openFavs(), desktop: () => { const t = cur(); t.desktop = !t.desktop; tabAct(t.desktop ? 'desktop' : 'mobile'); },
  zin: () => { zoom(0.1); menu(); }, zout: () => { zoom(-0.1); menu(); },
};
document.addEventListener('click', (e) => {
  const el = e.target.closest('[data-p]');
  if (!el) return;
  const p = el.dataset.p;
  closePop();
  if (PMENU[p]) PMENU[p](); else doMenu(p);
});

// Where one browses: the internet, or a chain.
chainMenu = function () {
  const t = cur(), w3 = t && t.mode === 'web3';
  const tile = (c) => `<button data-net="${c.key}" class="${w3 && t.chain === c.key ? 'on' : ''}">${coinImg(c.key)}${esc(c.name)}</button>`;
  openPop('chains', null, `<div class="lab">Internet</div><div class="cgrid"><button data-net="" class="${w3 ? '' : 'on'}">${ic('globe')}Web2</button></div>
    <div class="lab">Web3: pick a chain</div><div class="cgrid">${CHAINS.filter((c) => !c.test).map(tile).join('')}</div><div class="lab">Testnets</div><div class="cgrid">${CHAINS.filter((c) => c.test).map(tile).join('')}</div>`);
};
$('netbtn').onclick = () => chainMenu();
$('chains').addEventListener('click', (e) => {
  const b = e.target.closest('[data-net]');
  if (!b) return;
  closePop();
  const t = cur(), k = b.dataset.net;
  if (!k) { setMode('web2'); return t && t.url && !t.url.startsWith(W3) ? undefined : $('url').focus(); }
  t.chain = k;
  S.settings.chain = k;
  saveSettings();
  setMode('web3');
  go(W3 + '/?chain=' + k);
});

// A chain held down, in the explorer or in the list here: ask to make it the home chain.
function askHome(k) {
  const is = homeChain() === k;
  openPop('held', null, `<div class="hhome">${coinImg(k)}<b>${is ? `${esc(chainOf(k).name)} is your home chain` : `Set ${esc(chainOf(k).name)} as your home chain?`}</b><span class="muted">The explorer opens on your home chain, and new tabs start with it.</span></div><div class="mlist"><button data-home="1">${ic('star')}${is ? 'Stop using as home chain' : 'Yes, set as home chain'}</button><button data-home="">${ic('x')}${is ? 'Keep it' : 'No'}</button></div>`);
  $('held').onclick = (e) => {
    const x = e.target.closest('[data-home]');
    if (!x) return;
    closePop();
    if (!x.dataset.home) return;
    setHomeChain(is ? '' : k);
    const t = cur();
    if (!is && t && t.label && t.url && isHome(t.url)) go(W3 + '/?chain=' + k);
    else if (is && t && t.label && t.url && isHome(t.url)) tabAct('reload');
  };
}
$('chains').addEventListener('contextmenu', (e) => { const b = e.target.closest('[data-net]'); if (b) { e.preventDefault(); if (b.dataset.net) askHome(b.dataset.net); } });

// A link or a picture held down.
listen('phone-held', ({ payload: p }) => {
  const pick = /^http:\/\/web3\.localhost\/\?chain=([a-z]+)$/.exec(p.url || '');
  // (A chain card on the explorer's home page: the page opens its own "Set as home chain" when held.)
  if (pick && ARC.of(pick[1])) return;
  const b = (a, i, text) => `<button data-held="${a}">${ic(i)}${text}</button>`;
  openPop('held', null, `<div class="hurl">${esc(shown(p.url || (p.img.startsWith('data:') ? 'A picture' : p.img)))}</div><div class="mlist">
    ${p.url ? b('tab', 'plus', 'Open in a new tab') + b('private', 'mask', 'Open in a private tab') + b('copy', 'copy', 'Copy link') + b('share', 'share', 'Share link') : ''}${p.img ? b('save', 'down2', 'Save picture') + (p.img.startsWith('data:') ? '' : b('pic', 'image', 'Open picture')) : ''}</div>`);
  $('held').onclick = (e) => {
    const x = e.target.closest('[data-held]');
    if (!x) return;
    closePop();
    const was = cur(), words = p.url && (p.url.startsWith(W3) ? shown(p.url) : p.url);
    switch (x.dataset.held) {
      case 'tab': return newTab(p.url, { priv: was && was.priv });
      case 'private': return newTab(p.url, { priv: true });
      case 'copy': return navigator.clipboard.writeText(words).then(() => toast('Link copied'));
      case 'share': return invoke('phone_share', { text: words });
      case 'save': return invoke('phone_picture', { tab: was.label, url: p.img });
      case 'pic': return newTab(p.img, { priv: was && was.priv });
    }
  };
});

// ---------------------------------------------------------------- the open tabs

const SHOTS = new Map();
async function shoot() {
  const t = cur();
  if (!t) return;
  // (The start page is the frame's own: it can be pictured when nothing else is open over it.)
  const start = !$('start').hidden && !typing && $('side').hidden && $('scrim').hidden && $('switcher').hidden;
  if (start ? t.label || t.url : !t.label || wasOver) return;
  const s = await invoke('phone_shot', { start }).catch(() => null);
  if (s && cur() === t) keepShot(t.id, s);
}
function keepShot(id, s) {
  SHOTS.set(id, s);
  if (!$('switcher').hidden) cards();
}
// Tabs never pictured (opened behind, or left from last time): each is opened behind the cards and drawn, one by one.
let picturing = false;
async function pictureRest() {
  if (picturing) return;
  picturing = true;
  for (let n = 0; n < 8 && !$('switcher').hidden; n++) {
    const t = S.tabs.find((x) => x.id !== S.active && x.url && !SHOTS.has(x.id) && !x.noShot);
    if (!t) break;
    t.noShot = true;
    try {
      if (!t.label) {
        await go(t.url, t);
        for (let i = 0; i < 40 && t.loading && !$('switcher').hidden; i++) await new Promise((r) => setTimeout(r, 250));
      }
      const s = t.label && t.id !== S.active && await invoke('phone_shot', { tab: t.label });
      if (s) keepShot(t.id, s);
    } catch (e) {}
  }
  picturing = false;
}
listen('tab-load', ({ payload: p }) => {
  const t = S.tabs.find((x) => x.label === p.tab);
  if (!t || p.loading) return;
  t.noShot = false;
  setTimeout(() => { if (t === cur()) shoot(); }, 900);
});
$('tabsbtn').onclick = async () => {
  await Promise.race([shoot(), new Promise((r) => setTimeout(r, 400))]);
  cardsHtml = '';
  cards();
  $('switcher').hidden = false;
  const on = document.querySelector('.card.on');
  if (on) on.scrollIntoView({ block: 'center' });
  pictureRest();
};
let cardsHtml = '';
function cards() {
  const html = S.tabs.map((t) => {
    const s = SHOTS.get(t.id);
    return `<div class="card ${t.id === S.active ? 'on' : ''} ${t.priv ? 'priv' : ''}" data-card="${t.id}"><div class="ct"><span class="fav"${favStyle(t)}></span><span class="t">${esc(t.title || shown(t.url) || 'New tab')}</span><button class="x" data-cx="${t.id}" aria-label="Close">${ic('x')}</button></div><div class="shot"${s ? ` style="background-image:url('${s}')"` : ''}>${s ? '' : `<img src="${t.url && t.url.startsWith(W3) ? web3Pic(t.url) : 'logo.png'}" alt="">`}</div></div>`;
  }).join('') + `<button class="card add" data-new=""><span class="ct">New tab</span><span class="shot">${ic('plus')}</span></button><button class="card add priv" data-new="private"><span class="ct">Private tab</span><span class="shot">${ic('plus')}</span></button>`;
  if (html !== cardsHtml) $('cards').innerHTML = cardsHtml = html;
}
const shut = () => { $('switcher').hidden = true; };
$('swdone').onclick = shut;
$('swdone').innerHTML = '<svg class="i" viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>';
$('closeall').onclick = () => { for (const t of S.tabs.slice()) { SHOTS.delete(t.id); if (t.label) invoke('tab_close', { tab: t.label }); } S.tabs = []; S.active = null; shut(); newTab(); };
function closeCard(id) {
  SHOTS.delete(id);
  const last = S.tabs.length === 1;
  closeTab(id);
  if (last) shut(); else cards();
}
$('cards').addEventListener('click', (e) => {
  const x = e.target.closest('[data-cx]'), c = e.target.closest('[data-card]'), n = e.target.closest('[data-new]');
  if (n) { shut(); return void newTab(null, n.dataset.new ? { priv: true } : {}); }
  if (x) return closeCard(+x.dataset.cx);
  if (c) { shut(); activate(+c.dataset.card); }
});
// A card pushed aside closes its tab.
{
  let c = null, x0 = 0, y0 = 0, dx = 0;
  $('cards').addEventListener('touchstart', (e) => { c = e.target.closest('[data-card]'); x0 = e.touches[0].clientX; y0 = e.touches[0].clientY; dx = 0; }, { passive: true });
  $('cards').addEventListener('touchmove', (e) => {
    if (!c) return;
    dx = e.touches[0].clientX - x0;
    if (Math.abs(dx) < 12 || Math.abs(dx) < Math.abs(e.touches[0].clientY - y0)) { dx = 0; return; }
    c.style.transform = `translateX(${dx}px) rotate(${dx / 40}deg)`;
    c.style.opacity = String(Math.max(0.2, 1 - Math.abs(dx) / 260));
  }, { passive: true });
  $('cards').addEventListener('touchend', () => {
    if (!c) return;
    const k = c;
    c = null;
    if (Math.abs(dx) > 100) return closeCard(+k.dataset.card);
    k.style.transform = k.style.opacity = '';
  });
}
// The page left is pictured before another takes its place.
const deskNew = newTab;
newTab = function (url, opts) {
  if (S.tabs.length >= 100) { toast('That’s 100 tabs: close some first'); return cur(); }
  S.side = null;
  return deskNew(url, opts);
};
listen('phone-gone', ({ payload: p }) => {
  const t = S.tabs.find((x) => x.label === p.tab);
  if (!t) return;
  t.label = null;
  t.desktop = false;
  t.loading = false;
  if (t.id === S.active && t.url) go(t.url, t); else render();
});

// ---------------------------------------------------------------- panels

const toPhone = (h) => h.replace(/on this computer/g, 'on this phone').replace(/off this computer/g, 'off this phone').replace(/from this computer/g, 'from this phone').replace(/A password for this computer/g, 'A password for this phone').replace(/password for this computer/g, 'password for this phone').replace(/a lost computer means/g, 'a lost phone means');
const deskSide = sideMarkup;
let battery = null;
sideMarkup = function (b) {
  if (S.side === 'favs') return (b.innerHTML = favsMarkup());
  let h = deskSide(b);
  if (h === undefined) return h;
  h = toPhone(h);
  if (S.side === 'settings') {
    h = h.replace(/<div class="sec"><h4>Arcade on this (computer|phone)[\s\S]*?<\/div><\/div>/, '')
      .replace(' (after the one on this phone, when that\'s on)', '')
      .replace('Run in background: keep running when I close the window', 'Keep running when I close the app')
      .replace(/An icon by the clock shows[\s\S]*?right-click it to quit\./, `A notification shows the mesh and any inscription going out, and can quit it. An inscription always goes on until it is done.${battery ? '' : '</div><button class="btn grey" data-act="pbattery" style="margin-top:8px">Let it run without battery limits</button><div class="muted">So Android doesn’t stop it while the screen is off.'}`)
      .replace('kept by the browser engine in your Windows profile', 'inside this app, where other apps can’t read them')
      .replace('follows Windows', 'follows your phone')
      .replace('Open the welcome guide when the browser starts', 'Open the welcome guide each time the app starts');
  }
  if (S.side === 'wallet') h = bioInWallet(h);
  if (S.side === 'settings') h += bioInSettings();
  // The password manager: the phone's fingerprint, face or PIN, or the wallet password.
  if (S.side === 'passwords' && bio.on) h = h.replace('<input class="field" id="pw_gate" type="password" placeholder="Wallet password">', () => `<button class="btn full" data-act="ppwbio" style="margin-bottom:10px">Show with ${bioBy()}</button><input class="field" id="pw_gate" type="password" placeholder="Or your wallet password">`);
  if (S.side === 'downloads') h = h.replace('<div class="list">', '<button class="btn grey full" data-act="pdownloads">Open the phone’s Downloads</button><div class="list" style="margin-top:10px">');
  return (b.innerHTML = h);
};
const deskSheet = sheetHtml;
sheetHtml = (a) => toPhone(deskSheet(a)).replace(/(<input class="field" type="password" data-pw="[^>]*>)/, bio.on ? `${bioBtn('grey')}$1` : '$1');

// Quick unlock: the phone's fingerprint, face or own screen lock in place of the wallet's password (Bio.kt keeps it).
let bio = { can: false, on: false, pin: false };
const bioBy = () => 'fingerprint, face' + (bio.pin ? ' or phone PIN' : '');
const bioBtn = (k) => `<button class="btn full ${k}" data-act="pbio" style="margin-bottom:10px">Unlock with ${bioBy()}</button>`;
const bioTick = () => `<label class="muted" style="display:block;margin:10px 0"><input type="checkbox" id="w_bio"> Next time, unlock with my ${bioBy()}</label>`;
function bioInWallet(h) {
  if (h.includes('id="w_unlock"')) {
    if (bio.on) return h.replace('<input class="field" id="w_unlock" type="password" placeholder="Password" autofocus>', () => `${bioBtn('')}<input class="field" id="w_unlock" type="password" placeholder="Or your password">`);
    return bio.can ? h.replace('<div class="err" id="w_err">', () => bioTick() + '<div class="err" id="w_err">') : h;
  }
  return bio.can && h.includes('id="w_pw"') ? h.replace('<div class="err" id="w_err">', () => bioTick() + '<div class="err" id="w_err">') : h;
}
function bioInSettings() {
  if (!S.wallet.exists) return '';
  const body = bio.on ? `<div class="muted">On: your ${bioBy()} opens the wallet.</div><button class="btn grey" data-act="pbiooff" style="margin-top:8px">Turn off</button>`
    : !bio.can ? '<div class="muted">Set up a fingerprint, face or screen lock in your phone’s settings first.</div>'
    : `<div class="muted">Open the wallet with your ${bioBy()}. Anyone who can pass that check on this phone can open it too. Your password always works as well.</div><input class="field" id="p_biopw" type="password" placeholder="Your wallet password" autocomplete="off"><button class="btn" data-act="pbioon">Turn on</button>`;
  return `<div class="sec"><h4>Quick wallet unlock</h4>${body}</div>`;
}
const readBio = async () => { bio = (await invoke('phone_bio').catch(() => null)) || bio; renderSide(); };
async function bioKeep(password) {
  try { await invoke('phone_bio_set', { password }); toast('Quick unlock is on'); } catch (e) { if (e) toast(String(e), 6000); }
  await readBio();
}
async function bioUnlock() {
  if (bioUnlock.busy) return;
  bioUnlock.busy = true;
  const tab = walletView.tab;
  try { await invoke('phone_bio_unlock'); if (S.side === 'wallet') { freshView(); walletView.tab = tab; } await refreshWallet(); } catch (e) { if (e) toast(String(e), 6000); await readBio(); }
  bioUnlock.busy = false;
}
// The wallet's panel opened locked: the phone's check comes up at once.
window.quickUnlock = () => { if (bio.on) bioUnlock(); return bio.on; };
// The password manager opened: the phone's check comes up at once too.
window.pwQuick = () => { if (bio.on) IACTS.ppwbio(); return bio.on; };
const deskAct = act;
act = async function (a, el) {
  const to = { unlock: 'w_unlock', import: 'w_pw', create2: 'w_pw' }[a];
  const pw = to && $('w_bio') && $('w_bio').checked && $(to) ? $(to).value : '';
  const r = await deskAct(a, el);
  if (to || a === 'forget') { if (pw && S.wallet.exists && !S.wallet.locked) await bioKeep(pw); else await readBio(); }
  return r;
};
function favsMarkup() {
  return `<div class="sh"><h2>Favourites</h2></div><div class="list">${S.favs.map((f, i) => `<div class="it">${favPic(f, '<span class="coin">☆</span>')}<a class="grow" data-act="pfav" data-i="${i}">${esc(f.title || shown(f.url))}</a><button class="icon" data-act="punfav" data-i="${i}" aria-label="Remove">${ic('x')}</button></div>`).join('') || '<div class="muted">None yet: open a page, then ≡ → Add favourite.</div>'}</div>`;
}
const openFavs = () => { S.side = 'favs'; render(); };
Object.assign(IACTS, {
  pbattery() { invoke('phone_battery', { ask: true }); setTimeout(readBattery, 4000); },
  pbio() { return bioUnlock(); },
  async ppwbio() {
    try { await invoke('phone_bio_unlock'); await refreshWallet(); await window.pwLoad(); } catch (e) { if (e) toast(String(e), 6000); await readBio(); }
  },
  pbiooff() { return invoke('phone_bio_off').then(readBio); },
  pbioon() { const p = $('p_biopw').value; if (p) return bioKeep(p); $('p_biopw').focus(); },
  pdownloads() { invoke('phone_downloads'); },
  pfav(d) { S.side = null; const f = S.favs[+d.i]; if (isInscribe(f.url)) return openInscribe(); go(f.url); },
  punfav(d) { S.favs.splice(+d.i, 1); saveFavs(); render(); },
});
const readBattery = async () => { battery = await invoke('phone_battery').catch(() => true); renderSide(); };
// A page opened from a panel is what one wants to see then.
const deskGo = go;
go = function (url, t) { if (url && S.side && S.side !== 'info') { S.side = null; } return deskGo(url, t === undefined ? cur() : t); };
doMenu = ((was) => function (m) { if (m === 'favbar') return openFavs(); return was(m); })(doMenu);

// Find in page: how many, and the marks go when it is closed.
listen('phone-found', ({ payload: p }) => { $('findn').textContent = `${p.at}/${p.of}`; });
$('findq').addEventListener('input', () => { if ($('findq').value) find(false); else { $('findn').textContent = ''; noFind(); } });
const noFind = () => { const t = cur(); if (t && t.label) invoke('tab_find', { tab: t.label, text: '', back: false }); };
$('findclose').onclick = () => { $('findbar').hidden = true; S.find = false; $('findn').textContent = ''; $('findq').blur(); noFind(); };

// The phone's Back: what is open closes first. "true" when something did.
window.phoneBack = function () {
  if (S.pop) { closePop(); return true; }
  if (!$('switcher').hidden) { shut(); return true; }
  if (askBox) { askBox.res(false); askBox = null; renderSide(); return true; }
  if (S.side) {
    const b = document.querySelector('#sidebody .back[data-act="back"],#sidebody .back[data-act="mback"]');
    if (b) b.click(); else { S.side = null; render(); }
    return true;
  }
  if (S.approvals.length) { answerSheet(S.approvals[0].id, false); return true; }
  if (!$('findbar').hidden) { $('findclose').click(); return true; }
  if (typing) { $('url').blur(); return true; }
  return false;
};

// The phone's own bars wear the look's colours.
const deskLook = wearLook;
wearLook = function (l) {
  deskLook(l);
  const p = document.createElement('i');
  p.style.color = 'var(--panel)';
  document.body.append(p);
  const c = getComputedStyle(p).color.match(/[\d.]+/g).slice(0, 3).map(Number);
  p.remove();
  invoke('phone_bars', { color: '#' + c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join(''), light: c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11 > 150 });
};
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => wearLook(LOOK));

phoneReady();
readBattery();
readBio();
// (A screen lock may have been set up meanwhile.)
document.addEventListener('visibilitychange', () => { if (!document.hidden) readBio(); });

