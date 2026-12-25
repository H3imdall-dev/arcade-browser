// What an address holds, read over the mesh: its NFTs, tokens, dunes, names, other inscriptions and history. The Web3 address
// page (page.js) and the wallet (app.js) both show it.
'use strict';
window.HOLDINGS = {
  fresh: () => ({ dec: 8, unit: '', bal: null, tag: null, balErr: null, txs: null, hist: null, histErr: null, waiting: 0, nft: null, other: null, items: null, names: null, maps: null, mapErr: null, toks: null, dunes: null, duneErr: null, insErr: null, tokErr: null }),
  type: (i) => String(i.ct || i.content_type || i.type || (i.content && i.content.type) || '').split(';')[0].trim().toLowerCase(),
  /** A block-map claim ("4200000.dogemap"): the namespaces Arcade V1's maps index keeps (names.rs is_block_map). */
  mapClaim: (t) => (/^\d{1,10}\.[a-z0-9-]{0,60}(map|maps|mep)$/.test(String(t || '').trim()) ? String(t).trim() : null),
  seen: (t) => /^(image|video|audio|model)\//.test(t) || t === 'text/html',
  /** A mint of a launch ({"p":"mint","l":<launch>}): an item of a collection, drawn from its sheet (Arcade V1 draws it
   *  so too: explorer.rs with_item, the desktop's browse.js drawItem). Its `item`, when an arcade gave it. */
  isMint(i) {
    if (i.item || i.proto === 'mint') return true;
    const t = i.content && i.content.text;
    if (typeof t !== 'string' || t.length > 1000 || !/"p"\s*:\s*"mint"/.test(t)) return false;
    try { const o = JSON.parse(t); return o.p === 'mint' && /^[0-9a-f]{64}i\d+$/.test(String(o.l || '')); } catch (e) { return false; }
  },
  /** Draws item `it` ({items, c, n}) as an SVG: one cell of the collection's sheet per layer, stacked (the manifest's
   *  `cols` columns are the traits, its rows the layers; the items table's row `n` picks one trait per layer, -1 none).
   *  `base`: where /content/ is read ("" on a Web3 page, the Web3 host in the browser's own window). Kept in memory
   *  only. -> {svg, names} or null. */
  async itemSvg(it, base) {
    const ID = /^[0-9a-f]{64}i\d+$/;
    if (!it || !ID.test(String(it.items || '')) || !Number.isInteger(Number(it.n))) return null;
    const J = (HOLDINGS._json = HOLDINGS._json || new Map());
    const get = (id) => {
      if (!J.has(id)) J.set(id, fetch(`${base}/content/${id}`).then((r) => (r.ok ? r.json() : null)).catch(() => null));
      return J.get(id);
    };
    const t = await get(it.items);
    if (!t || t.p !== 'matrix-items' || !ID.test(String(t.c || ''))) return null;
    const m = await get(t.c);
    const cells = Array.isArray(t.t) ? t.t[Number(it.n)] : null;
    const ok = (v, max) => Number.isInteger(v) && v > 0 && v <= max;
    if (!m || m.p !== 'matrix' || !Array.isArray(cells) || !Array.isArray(m.cell) || !ok(m.cell[0], 8192) || !ok(m.cell[1], 8192) || !ok(m.cols, 4096)
      || !Array.isArray(m.layers) || !m.layers.length || m.layers.length > 256 || !ID.test(String(m.sheet || ''))) return null;
    const [w, h] = m.cell, L = m.layers;
    const used = cells.map((c, r) => (Number.isInteger(c) && c >= 0 && c < m.cols && r < L.length ? [c, r] : null)).filter(Boolean);
    const key = 's' + Math.random().toString(36).slice(2, 9);
    const svg = `<svg class="citem" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}"><defs><image id="${key}" href="${base}/content/${m.sheet.toLowerCase()}" width="${m.cols * w}" height="${L.length * h}"/></defs>`
      + used.map(([c, r]) => `<svg viewBox="${c * w} ${r * h} ${w} ${h}"><use href="#${key}"/></svg>`).join('') + '</svg>';
    const names = used.map(([c, r]) => (Array.isArray(L[r].traits) && typeof L[r].traits[c] === 'string' ? L[r].traits[c].slice(0, 60) : null)).filter(Boolean);
    return { svg, names, title: typeof m.title === 'string' ? m.title.slice(0, 80) : '' };
  },
  /** Fills each element with data-mappic="<claim>" (a block map, as "4200000.dogemap") with the map's picture: its block's
   *  transactions as squares (Arcade V1's explorer.map_picture, dogemap-mondrian/1), read over the mesh with `x`. Kept in
   *  memory only; an arcade without that read leaves the block's number on the tile. One read at a time. The element's
   *  data-chain, else `chain`. With data-mapid (an inscription id): drawn only when that inscription is the claim that
   *  counts (explorer.map), else marked "claimed earlier" (a later claim of a number is no map). */
  fillMaps(root, chain, x) {
    const P = (HOLDINGS._pics = HOLDINGS._pics || new Map()), F = (HOLDINGS._firsts = HOLDINGS._firsts || new Map());
    const show = (el, u) => {
      if (!el.isConnected || el.querySelector('img')) return;
      if (!u) { el.classList.add('nopic'); return; }
      const img = document.createElement('img');
      img.src = u; img.alt = ''; img.decoding = 'async';
      el.replaceChildren(img);
    };
    const els = [...root.querySelectorAll('[data-mappic]')].filter((el) => !el.dataset.drawn);
    els.forEach((el) => { el.dataset.drawn = '1'; });
    (HOLDINGS._picQ = (HOLDINGS._picQ || Promise.resolve()).then(async () => {
      for (const el of els) {
        const c = el.dataset.chain || chain, claim = el.dataset.mappic, k = c + ':' + claim;
        if (el.dataset.mapid) {
          if (!F.has(k)) F.set(k, await x(c, 'explorer.map', { claim }).then((m) => (m && m.id) || null).catch(() => undefined));
          const first = F.get(k);
          if (first === undefined) { F.delete(k); continue; }
          if (first !== el.dataset.mapid) { el.classList.add('later'); el.title = 'Someone claimed this block earlier: this one is no map'; continue; }
        }
        if (!P.has(k)) {
          if (!el.isConnected) { delete el.dataset.drawn; continue; }
          const r = await x(c, 'explorer.map_picture', { map: claim }).catch(() => null);
          const svg = r && typeof r.svg === 'string' && r.svg.startsWith('<svg ') && r.svg.length < 4e6 ? r.svg : null;
          P.set(k, svg ? 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(svg) : null);
        }
        // (A lane draws its cards twice: each copy of this tile gets the picture.)
        document.querySelectorAll('[data-mappic]').forEach((y) => { if (y.dataset.mappic === claim && (y.dataset.chain || chain) === c && (!el.dataset.mapid || y.dataset.mapid === el.dataset.mapid)) show(y, P.get(k)); });
      }
    }));
  },
  /** Fills each element with data-citem="<inscription id>" (one of `list`) with its drawing. */
  fillItems(root, list, base) {
    root.querySelectorAll('[data-citem]').forEach(async (el) => {
      if (el.dataset.drawn) return;
      el.dataset.drawn = '1';
      const i = list.find((y) => y.id === el.dataset.citem);
      const d = i && i.item && (await HOLDINGS.itemSvg(i.item, base).catch(() => null));
      if (!el.isConnected) return;
      if (!d) { el.innerHTML = `<span class="cimiss">${i && i.itemErr ? 'a mint that didn’t count' : i && !i.item ? 'reading…' : 'can’t be drawn'}</span>`; if (i && !i.item && !i.itemErr) delete el.dataset.drawn; return; }
      el.innerHTML = d.svg;
      el.title = d.names.join(', ');
      const cap = el.parentElement && el.parentElement.querySelector('[data-cnames]');
      if (cap) cap.textContent = [d.title, ...d.names].filter(Boolean).join(' · ');
    });
  },
  /** Fills `S` as answers come, calling `draw` each time. `io`: x(chain, cmd, req), texts(ids), dunes(). */
  async read(chain, a, S, io, show) {
  const x = io.x;
  // (Films, sounds and 3D models are looked at as pictures are: an arcade's answer has them among the others.)
  const draw = () => {
    // Collection items out of the other lists, into their own (each id once).
    const mints = [].concat(S.nft || [], S.other || []).filter(HOLDINGS.isMint);
    if (mints.length) {
      S.nft = S.nft && S.nft.filter((i) => !mints.includes(i));
      S.other = S.other && S.other.filter((i) => !mints.includes(i));
      const have = new Set((S.items || []).map((i) => i.id));
      S.items = (S.items || []).concat(mints.filter((i) => !have.has(i.id) && have.add(i.id)));
      items();
    }
    if (S.nft && S.other && !S.items) S.items = [];
    if (S.nft && S.other) { const m = S.other.filter((i) => HOLDINGS.seen(HOLDINGS.type(i))); if (m.length) { S.nft = S.nft.concat(m); S.other = S.other.filter((i) => !m.includes(i)); } }
    show();
  };
  const full = x(chain, 'explorer.address', { address: a, img: 'links', split: true, ins_limit: 500, history_limit: 500 });
  // Whether the linked arcade answered in full; until it says so (it can take a while), the pieces are read too.
  let whole = false;
  const part = (f) => async () => { try { await f(); } catch (e) { return e; } return null; };
  const history = part(async () => {
    const r = (await x(chain, 'explorer.activity', { addresses: [a] })).addresses[a];
    if (!r) throw new Error('No arcade sent its history.');
    if (whole) return;
    const row = (w) => (h) => ({ txid: h.txid, time: h.time, height: h.height, received: h.received, sent: h.spent, waiting: w });
    S.hist = (r.waiting || []).map(row(true)).concat((r.confirmed || []).map(row(false)).reverse());
    S.txs = S.hist.length;
  });
  const held = part(async () => {
    const items = [];
    for (let total = 1; items.length < total && items.length < 10000;) {
      const r = await x(chain, 'explorer.held', { address: a, offset: items.length, limit: 500 });
      total = r.total;
      if (!(r.items || []).length) break;
      items.push(...r.items);
      if (whole) return;
    }
    items.sort((p, q) => (q.n || 0) - (p.n || 0));
    // As Arcade sorts them (explorer.rs ins_class): token operations, names, pictures and pages, the rest.
    const base = (i) => String(i.ct || '').split(';')[0].trim().toLowerCase();
    const is20 = (p) => /-20$/i.test(p || '');
    const small = items.filter((i) => is20(i.p) || ((/^text\/(?!html)/.test(base(i)) || base(i) === 'application/json') && i.size != null && i.size <= 1000));
    const pics = new Set(items.filter((i) => !is20(i.p) && (HOLDINGS.seen(base(i)) || !i.ct)));
    if (whole) return;
    S.nft = [...pics];
    draw();
    const text = {};
    for (let at = 0; at < small.length; at += 64) {
      Object.assign(text, await io.texts(small.slice(at, at + 64).map((i) => i.id)));
    }
    if (whole) return;
    const ticks = new Map(), names = [], other = [];
    let unread = 0;
    for (const i of items) {
      if (pics.has(i)) continue;
      const t = text[i.id];
      let o = null;
      try { o = t && t.trim()[0] === '{' ? JSON.parse(t) : null; } catch (e) {}
      if (o && is20(o.p) && o.op && o.tick != null) { const k = String(o.tick).toLowerCase(); if (!ticks.has(k)) ticks.set(k, String(o.tick)); }
      else if (is20(i.p)) unread++;
      else if (t && HOLDINGS.mapClaim(t)) continue;
      else if (t && /^(?!-)[a-z0-9-]{1,63}(?<!-)\.(?!-)[a-z0-9-]{1,63}(?<!-)$/i.test(t.trim())) names.push({ name: t.trim().toLowerCase(), id: i.id });
      else if (o && o.p === 'dns' && o.op === 'reg' && typeof o.name === 'string') names.push({ name: o.name.trim().toLowerCase(), id: i.id });
      else other.push(t ? Object.assign({ content: { text: t } }, i) : i);
    }
    S.other = other;
    S.names = names;
    draw();
    await Promise.all([tokens(ticks, unread), firsts(names)]);
  });
  // A mint without its item (an arcade that only borrows the chain gives none): which launch and number, from an
  // arcade keeping the chain (explorer.mint_of, then the launch's tables from explorer.launch).
  const launches = new Map();
  let itemsBusy = false;
  async function items() {
    if (itemsBusy) return;
    itemsBusy = true;
    try {
      for (let k = 0; k < 200; k++) {
        const i = (S.items || []).find((y) => !y.item && !y.itemErr);
        if (!i) break;
        try {
          const m = await x(chain, 'explorer.mint_of', { id: i.id });
          if (!m || !m.launch || m.n == null) throw new Error('not a mint that counted');
          if (!launches.has(m.launch)) launches.set(m.launch, x(chain, 'explorer.launch', { launch: m.launch }).catch(() => null));
          const l = await launches.get(m.launch);
          if (!l || !l.items) throw new Error('its launch couldn’t be read');
          i.item = { launch: m.launch, n: m.n, items: l.items, c: l.c };
        } catch (e) { i.itemErr = String((e && e.message) || e); }
        show();
      }
    } finally { itemsBusy = false; }
  }
  // HDPlay game items held here, of every game (explorer.hdplay_items; docs/HDPLAY.md): an opened one gets a stamp on
  // its picture, with what it rolled.
  async function hdItems() {
    try {
      const r = await x(chain, 'explorer.hdplay_items', { address: a });
      const m = {};
      for (const c of (r && r.items) || []) if (c.counts) m[c.id] = { opened: !!c.opened, kind: c.kind, roll: c.roll || null };
      S.hdItems = m;
    } catch (e) { S.hdItems = null; }
  }
  // Block maps ("4200000.dogemap"): the claims this address holds, from an arcade keeping them by inscription
  // (explorer.maps_held), else read from its text inscriptions; each checked as the first claim (explorer.map).
  async function maps() {
    const out = [];
    try {
      for (let off = 0; ;) {
        const r = await x(chain, 'explorer.maps_held', { address: a, offset: off, n: 500 });
        if (!r || r.complete !== true) throw new Error('still filling');
        for (const m of r.items || []) out.push({ name: m.claim, id: m.id, n: m.number, first: true });
        off += (r.items || []).length;
        if (!(r.items || []).length || off >= (r.total || 0)) break;
      }
      S.maps = out;
      return draw();
    } catch (e) { out.length = 0; }
    const small = [];
    for (let total = 1, at = 0; at < total && at < 20000;) {
      const r = await x(chain, 'explorer.held', { address: a, offset: at, limit: 500 });
      total = r.total;
      if (!(r.items || []).length) break;
      at += r.items.length;
      small.push(...r.items.filter((i) => /^text\/plain/i.test(String(i.ct || '')) && i.size != null && i.size < 32));
    }
    for (let at = 0; at < small.length; at += 64) {
      const t = await io.texts(small.slice(at, at + 64).map((i) => i.id));
      for (const i of small.slice(at, at + 64)) { const c = HOLDINGS.mapClaim(t[i.id]); if (c) out.push({ name: c, id: i.id, n: i.n }); }
      S.maps = out.slice();
      draw();
    }
    S.maps = out;
    draw();
    for (const m of out.slice(0, 300)) {
      const r = await x(chain, 'explorer.map', { claim: m.name }).catch(() => null);
      if (r && r.id) { m.first = r.id === m.id; show(); }
    }
  }
  // A name counts for whoever claimed it first.
  async function firsts(names) {
    for (const n of names.slice(0, 40)) {
      const r = await x(chain, 'explorer.name', { name: n.name }).catch(() => null);
      const ids = r && (r.readings || []).map((y) => y.id);
      if (ids && ids.length) n.first = ids.includes(n.id);
    }
  }
  // An address's balance of a token is in the token's list of holders.
  async function tokens(ticks, unread) {
    const PAGES = 10;
    const rows = [];
    try {
      for (const [k, shown] of ticks) {
        let t = { tick: k, shown }, off = 0;
        try {
          for (let p = 0; p < PAGES; p++) {
            const v = await x(chain, 'explorer.token', { tick: k, offset: off, n: 100 });
            t.dec = v.dec;
            t.shown = v.shown || shown;
            const me = (v.top || []).find((h) => h.address === a);
            if (me) { t.overall = me.overall; t.transferable = me.transferable; break; }
            off += (v.top || []).length;
            if (!(v.top || []).length || off >= v.total) { t = null; break; }
          }
          if (t && t.overall == null) t.why = 'It isn’t among the token’s ' + off.toLocaleString() + ' biggest holders';
        } catch (e) {
          // (A tick never deployed, or a mint that didn't count: nothing is held.)
          if (/^no token /i.test(e.message)) t = null; else if (/published @handle|claim yours/i.test(e.message)) throw e; else t.why = e.message;
        }
        if (t) rows.push(t);
        if (whole) return;
      }
      S.tokNote = 'Read from the token inscriptions held here: a token whose inscriptions are all gone from this address isn’t listed.' + (unread ? ` ${unread.toLocaleString()} token inscriptions couldn’t be read.` : '');
      S.toks = rows.sort((p, q) => p.tick.localeCompare(q.tick));
    } catch (e) { S.tokErr = e; }
  }
  const dunes = part(async () => {
    const r = await io.dunes();
    if (S.dunes) return;
    S.dunes = r.dunes;
    S.duneUnread = r.unread;
  });
  const pieces = Promise.all([chain === 'doge' && dunes().then((e) => { if (e && !S.dunes) S.duneErr = e; draw(); }), chain === 'doge' && hdItems().then(draw), history().then((e) => { if (e && !whole) S.histErr = e; draw(); }), held().then((e) => { if (e && !whole) { S.insErr = e; } draw(); }), part(maps)().then((e) => { if (e) S.mapErr = e; draw(); })]);
  try {
    const v = await full;
    S.dec = v.decimals == null ? 8 : v.decimals;
    S.unit = v.unit || '';
    S.bal = v.balance;
    S.tag = v.tag;
    // (Only an arcade keeping the dunes index gives them.)
    if (Array.isArray(v.dunes)) { S.dunes = v.dunes; S.duneUnread = 0; S.duneErr = null; }
    if (v.inscription_counts) {
      whole = true;
      S.nft = v.inscriptions || [];
      S.other = v.other_inscriptions || [];
      S.items = null;
      S.names = (v.names || []).filter((n) => !HOLDINGS.mapClaim(n.name));
      S.toks = v.tokens || [];
      S.hist = v.history || [];
      S.txs = v.tx_count;
      S.histErr = S.insErr = S.tokErr = null;
    }
  } catch (e) { S.balErr = e; }
  draw();
  await pieces;
  },
};
