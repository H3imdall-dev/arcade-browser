// The Inscribe tab's bigger makers, after Arcade's own (dist/inscribe.js): a website or app, a library, a collection, and
// posts on a coin's feed. Each makes one list of inscriptions, in order: a later one names an earlier one by a stand-in
// as long as an id, which the browser fills in when it signs them all (inscribe.rs). What is on the chain already, byte
// for byte, is used by its id and never paid for again.
'use strict';
// eslint-disable-next-line no-unused-vars
const MAKERS = (kit) => {
  const { $, ask, size, TEXT, typeOf, nameOk, ends, cost, send, foot, say } = kit;
  const DUMMY = '0'.repeat(64) + 'i0';
  const JSONT = 'application/json';
  const enc = (t) => new TextEncoder().encode(t);
  const b64 = (u) => { let s = ''; for (let i = 0; i < u.length; i += 32768) s += String.fromCharCode.apply(null, u.subarray(i, i + 32768)); return btoa(s); };
  const shaHex = async (u) => [...new Uint8Array(await crypto.subtle.digest('SHA-256', u))].map((b) => b.toString(16).padStart(2, '0')).join('');
  const body = () => $('i_body');
  const walletNote = () => (kit.info().wallet.exists ? '' : '<div class="notice">You need a wallet to inscribe: press <b>Make a wallet</b> at the top right.</div>');
  const how = (rows) => `<details class="card how"><summary>How it works</summary>${rows.map(([k, t]) => `<p><b>${k}</b> ${t}</p>`).join('')}</details>`;
  const on = (sel, ev, f) => body().querySelectorAll(sel).forEach((e) => { e[ev] = (x) => f(e, x); });

  /** One job's list: `add` gives what later ones name an item by (its id on the chain, or a stand-in). */
  function list() {
    const nonce = [...crypto.getRandomValues(new Uint8Array(28))].map((b) => b.toString(16).padStart(2, '0')).join('');
    const items = [], mark = (n) => nonce + n.toString(16).padStart(8, '0') + 'i0';
    return {
      items,
      add(it) { items.push(it); return mark(items.length - 1); },
      /** JSON naming earlier items. */
      json(name, kind, obj, more) {
        const text = JSON.stringify(obj);
        return this.add(Object.assign({ name, type: JSONT, kind, text, refs: items.map((_, n) => [mark(n), n]).filter(([m]) => text.includes(m)) }, more));
      },
    };
  }
  /** The id of exactly these bytes on this chain, or null. */
  async function onChain(sha) {
    try { const r = await x(kit.chain(), 'explorer.find_sha', { sha256: sha }); return r && r.found ? String(r.id) : null; } catch (e) { return null; }
  }

  // ---------------------------------------------------------------- a website or app, and a library

  const fresh = (kind) => ({ kind, chain: kit.chain(), name: '', state: null, files: [], entry: '/index.html', mounts: [], title: '', version: '', license: '', shelf: null, linked: false, lid: '', lstate: null });
  const made = { site: null, library: null };
  let s = null;

  function site(kind) {
    s = made[kind];
    if (!s || s.chain !== kit.chain()) {
      const old = s;
      s = made[kind] = fresh(kind);
      // The same folder for another chain: looked up there again.
      if (old) { Object.assign(s, { files: old.files.map((f) => Object.assign({}, f, { state: 'look', found: null })), entry: old.entry, title: old.title, version: old.version, license: old.license }); lookUp(s); }
    }
    drawSite();
    if (!s.shelf) {
      const me = s;
      x(me.chain, 'explorer.libraries', {}).then((r) => { me.shelf = r.libraries || []; }, () => { me.shelf = []; }).then(() => { if (s === me && $('m_shelf')) drawShelf(); });
    }
  }

  const lib = () => s.kind === 'library';
  const cleanName = () => s.name.trim().toLowerCase();
  const pre = () => (lib() && s.version.trim() ? '/' + s.version.trim() : '');

  function drawSite() {
    if (!body()) return;
    const html = s.files.filter((f) => /^text\/html/.test(f.type));
    if (!html.some((f) => f.path === s.entry)) s.entry = html.length ? html[0].path : s.files.length ? s.files[0].path : '/index.html';
    const L = lib();
    body().innerHTML = `${walletNote()}<div class="ibox">
      ${L ? how([['What it is.', 'Code, styles, fonts or art many sites reuse: inscribed once, then any site mounts it by its id. An update never breaks a site that mounted an older one.'], ['A name is optional.', 'With one, people can find it and see its versions.']])
    : how([['What you need.', 'A name, and the folder of your site: index.html and what it loads, linked by relative paths.'], ['How it is laid out.', 'Each file is one inscription, and a last one (the deploy) says which path is which file. Every arcade serves it.'], ['Updates.', 'A new version costs only the files that changed and one new deploy.'], ['Who counts.', 'Only the name holder’s deploy is the site, so it goes out once the name is yours.']])}
      <div class="card mk"><h3>${L ? '1. What it is' : '1. The name'}</h3>
        ${L ? `<div class="row"><label class="f">Title<input class="in" id="m_title" value="${esc(s.title)}" placeholder="three.js"></label><label class="f">Version<input class="in" id="m_ver" value="${esc(s.version)}" placeholder="1.0.0"></label><label class="f">License<input class="in" id="m_lic" value="${esc(s.license)}" placeholder="MIT"></label></div>` : ''}
        <label class="f">${L ? 'Name (optional)' : 'Name'}<input class="in" id="m_name" value="${esc(s.name)}" placeholder="yourname.${esc(ends()[0])}" spellcheck="false" autocomplete="off"></label><div id="m_state"></div></div>
      <div class="card mk"><h3>2. The files</h3>
        ${L ? '' : `<label class="dim"><input type="checkbox" id="m_linked" ${s.linked ? 'checked' : ''}> My website is on the chain already: link that inscription</label>`}
        ${s.linked ? `<div class="row"><input class="in mono" id="m_lid" style="flex:1" value="${esc(s.lid)}" placeholder="its inscription id (…i0)" spellcheck="false"><button class="btn ghost" id="m_lcheck">Check</button></div>
          <p class="dim">For a page that is one HTML file: its styles and scripts inside, other inscriptions as /content/&lt;id&gt;.</p><div id="m_lstate"></div>`
    : `<div class="drop" id="m_drop" tabindex="0" role="button">Drop the folder here, or click to choose it<br><small>Up to ${size(kit.C().most)} a file. Files already on ${esc(kit.C().name)} are used, not paid for again.</small></div><input type="file" id="m_dir" webkitdirectory multiple hidden>
          ${s.files.length ? `<table class="map">${s.files.map((f, i) => `<tr><td class="mono">${esc(pre() + f.path)}</td><td>${f.state !== 'done' ? '<span class="dim">looking it up…</span>' : f.found ? '<span class="good">on the chain, free</span>' : `new · ${size(f.bytes.length)}`}</td><td class="num"><button class="btn ghost" data-off="${i}">Remove</button></td></tr>`).join('')}</table>` : ''}
          ${html.length > 1 ? `<label class="f">Opens at<select class="in" id="m_entry">${html.map((f) => `<option ${f.path === s.entry ? 'selected' : ''}>${esc(f.path)}</option>`).join('')}</select></label>` : ''}`}</div>
      ${s.linked ? '' : `<div class="card mk"><h3>3. Libraries it uses <span class="dim">(optional: mounted, never copied)</span></h3><div id="m_shelf"></div>
        ${s.mounts.map((m, i) => `<div class="row"><span class="mono">${esc(m.prefix)} → ${esc(short(m.id, 8))}</span><button class="btn ghost" data-unmount="${i}">Remove</button></div>`).join('')}
        <div class="row"><input class="in mono" id="m_pre" style="flex:1" placeholder="/lib/name/" spellcheck="false"><input class="in mono" id="m_mid" style="flex:2" placeholder="a library's deploy id (…i0)" spellcheck="false"><button class="btn ghost" id="m_mount">Mount by id</button></div></div>`}
      ${L ? `<div id="m_to" ${cleanName() ? 'hidden' : ''}>${kit.toField()}</div>` : ''}<p class="dim" id="m_own" ${L && !cleanName() ? 'hidden' : ''}>This goes to your own wallet: arcades show a ${L ? 'library under its name' : 'website'} only when the wallet that made it holds the name.</p>${foot(L ? 'Inscribe the library' : 'Inscribe the website')}</div>`;
    for (const [id, k] of [['m_title', 'title'], ['m_ver', 'version'], ['m_lic', 'license']]) if ($(id)) $(id).oninput = (e) => { s[k] = e.target.value; priceSite(); };
    if ($('m_ver')) $('m_ver').onchange = drawSite;
    $('m_name').oninput = (e) => { s.name = e.target.value; if ($('m_to')) $('m_to').hidden = !($('m_own').hidden = !cleanName()); s.state = null; drawName(); priceSite(); clearTimeout(s.t); const me = s; s.t = setTimeout(() => checkName(me), 500); };
    if ($('m_linked')) $('m_linked').onchange = (e) => { s.linked = e.target.checked; drawSite(); };
    if (s.linked) {
      $('m_lid').oninput = (e) => { s.lid = e.target.value; s.lstate = null; drawLinked(); priceSite(); };
      $('m_lid').onkeydown = (e) => { if (e.key === 'Enter') checkLinked(); };
      $('m_lcheck').onclick = checkLinked;
      drawLinked();
    } else {
      const d = $('m_drop'), dir = $('m_dir');
      d.onclick = () => dir.click();
      d.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); dir.click(); } };
      d.ondragover = (e) => { e.preventDefault(); d.classList.add('over'); };
      d.ondragleave = () => d.classList.remove('over');
      d.ondrop = async (e) => {
        e.preventDefault();
        d.classList.remove('over');
        const es = [...e.dataTransfer.items].map((i) => i.webkitGetAsEntry && i.webkitGetAsEntry()).filter(Boolean), out = [];
        for (const en of es) await walk(en, '', out);
        addFiles(out);
      };
      dir.onchange = () => addFiles([...dir.files].map((f) => ({ f, path: f.webkitRelativePath || f.name })));
      if ($('m_entry')) $('m_entry').onchange = (e) => { s.entry = e.target.value; priceSite(); };
      on('[data-off]', 'onclick', (b) => { s.files.splice(+b.dataset.off, 1); drawSite(); });
      on('[data-unmount]', 'onclick', (b) => { s.mounts.splice(+b.dataset.unmount, 1); drawSite(); });
      $('m_mount').onclick = () => {
        const id = $('m_mid').value.trim().toLowerCase(), p = $('m_pre').value.trim().toLowerCase();
        if (!/^[0-9a-f]{64}(i0)?$/.test(id) || !/^\/[a-z0-9._/-]+$/.test(p)) return say('i_msg', 'A mount is a path like /lib/name/ and a library’s deploy id.', 'bad');
        s.mounts.push({ prefix: p.endsWith('/') ? p : p + '/', id: id.endsWith('i0') ? id : id + 'i0' });
        drawSite();
      };
      drawShelf();
    }
    $('i_go').onclick = () => { const j = siteJob(); if (j) send(j.items, false, j.title); };
    drawName();
    priceSite();
  }

  async function walk(en, at, out) {
    if (en.isFile) out.push({ f: await new Promise((ok, no) => en.file(ok, no)), path: at + en.name });
    else if (en.isDirectory) {
      const r = en.createReader();
      for (;;) {
        const part = await new Promise((ok, no) => r.readEntries(ok, no));
        if (!part.length) break;
        for (const e of part) await walk(e, at + en.name + '/', out);
      }
    }
  }
  async function addFiles(all) {
    const me = s, left = [];
    for (const { f, path } of all) {
      if (/(^|\/)\.[^/]/.test(path)) continue; // .git, .DS_Store …
      // (The dropped folder's own name is no part of the path.)
      const ps = path.split('/').filter(Boolean), p = '/' + (ps.length > 1 ? ps.slice(1) : ps).join('/').toLowerCase();
      if (!f.size || f.size > kit.C().most) { left.push(`${p} (${f.size ? size(f.size) : 'empty'})`); continue; }
      if (me.files.length >= 490) { left.push(p); continue; }
      me.files = me.files.filter((y) => y.path !== p);
      me.files.push({ path: p, type: typeOf(f), bytes: new Uint8Array(await f.arrayBuffer()), state: 'look' });
    }
    me.files.sort((a, b) => a.path.localeCompare(b.path));
    if (me.files.some((f) => f.path === '/index.html')) me.entry = '/index.html';
    if (s !== me) return;
    drawSite();
    if (left.length) say('i_msg', `Left out, empty or too big: ${left.slice(0, 5).join(', ')}${left.length > 5 ? ` and ${left.length - 5} more` : ''}.`, 'bad');
    lookUp(me);
  }
  async function lookUp(me) {
    await Promise.all(me.files.filter((f) => f.state === 'look').map(async (f) => {
      f.state = 'asked';
      f.sha = f.sha || await shaHex(f.bytes);
      f.found = await onChain(f.sha);
      f.state = 'done';
    }));
    if (s === me && kit.chain() === me.chain && $('m_name')) drawSite();
  }

  async function checkName(me) {
    const n = me.name.trim().toLowerCase(), put = (v) => { if (me.name.trim().toLowerCase() === n) { me.state = v; if (s === me && $('m_state')) { drawName(); priceSite(); } } };
    if (!n) return put(null);
    if (!nameOk(n)) return put({ bad: `${n} isn't a name: one dot, letters, digits and inner hyphens.` });
    put({ wait: true });
    try {
      const v = await kit.nameOf(me.chain, n);
      if (!v.claim) return put({ free: true });
      const mine = (await ask('_ins_info', { chain: me.chain })).wallet.address;
      const prev = v.site && v.site.id || null;
      if (v.holder && v.holder === mine) return put({ mine: true, prev });
      put(mine ? { bad: `${n} is held by ${v.holder || 'someone else'}, not by this wallet.` } : { held: v.holder || 'someone' });
    } catch (e) { put({ bad: `Couldn't check ${n}: ${e.message}` }); }
  }
  function drawName() {
    const st = s.state, e = $('m_state');
    if (!e) return;
    const n = esc(cleanName());
    e.innerHTML = !st ? '' : st.wait ? '<span class="dim">Checking…</span>' : st.bad ? `<span class="bad">${esc(st.bad)}</span>` : st.free ? `<span class="good">${n} is free: it is claimed first, in the same job.</span>`
      : st.mine ? `<span class="good">You hold ${n}${st.prev ? ': this replaces the website it has now' : ''}.</span>` : `${n} is held by <span class="mono">${esc(st.held)}</span>. If that is you, open your wallet. <button class="btn ghost" id="m_again">Check again</button>`;
    if ($('m_again')) $('m_again').onclick = async () => { const me = s; if (!(await ask('_ins_info', { chain: me.chain })).wallet.address) askBrowser('wallet'); checkName(me); };
  }

  async function checkLinked() {
    const me = s, raw = me.lid.trim().toLowerCase(), id = /^[0-9a-f]{64}$/.test(raw) ? raw + 'i0' : raw;
    const put = (v) => { if (me.lid.trim().toLowerCase() === raw) { me.lstate = v; if (s === me && $('m_lstate')) { drawLinked(); priceSite(); } } };
    if (!/^[0-9a-f]{64}i\d+$/.test(id)) return put({ bad: 'That isn’t an inscription id.' });
    put({ wait: true });
    try {
      const v = await x(me.chain, 'explorer.inscription', { id }), ct = String(v.ct || v.content_type || (v.content && v.content.type) || '');
      put(/^\s*text\/html\b/i.test(ct) || (v.content && v.content.kind === 'html') ? { ok: true, id: String(v.id || id), n: v.n } : { bad: `That is ${ct || 'something else'}, not a web page.` });
    } catch (e) { put({ bad: `Couldn't find it: ${e.message}` }); }
  }
  function drawLinked() {
    const l = s.lstate, e = $('m_lstate');
    if (e) e.innerHTML = !l ? '' : l.wait ? '<span class="dim">Looking it up…</span>' : l.bad ? `<span class="bad">${esc(l.bad)}</span>` : `<span class="good">Found${l.n != null ? ` #${Number(l.n).toLocaleString()}` : ''}: a web page. Your name will open it.</span>`;
  }

  function drawShelf() {
    const e = $('m_shelf');
    if (!e) return;
    e.innerHTML = !s.shelf ? '<span class="dim">Reading the libraries on this chain…</span>' : !s.shelf.length ? `<span class="dim">No libraries on ${esc(kit.C().name)} yet.</span>` : s.shelf.slice(0, 12).map((l, i) => `<div class="row"><span style="flex:1"><b>${esc(l.title || l.name || 'untitled')}</b> ${esc(l.version || '')} <span class="dim">${l.license ? esc(l.license) + ' · ' : ''}${l.named && l.name ? 'by the holder of ' + esc(l.name) : 'unnamed, anyone’s: check it first'} · ${esc(l.files)} files · used by ${esc(l.mounted_by)}</span></span>
      ${s.mounts.some((m) => m.id === l.id) ? '<span class="good">mounted</span>' : `<button class="btn ghost" data-shelf="${i}">Mount</button>`}</div>`).join('');
    on('[data-shelf]', 'onclick', (b) => { const l = s.shelf[+b.dataset.shelf]; s.mounts.push({ prefix: `/lib/${String(l.title || l.name || 'lib').toLowerCase().replace(/[^a-z0-9.-]+/g, '-')}/`, id: l.id }); drawSite(); });
  }

  /** The job as it stands, or null while something is missing. */
  function siteJob() {
    const st = s.state || {}, L = lib(), name = cleanName();
    if (!(L && !name) && !st.free && !st.mine) return null;
    if (L && !s.title.trim()) return null;
    if (s.linked ? !(s.lstate && s.lstate.ok) : !s.files.length || s.files.some((f) => f.state !== 'done')) return null;
    const j = list(), map = {}, sha = {}, seen = {};
    if (name && st.free) j.add({ name: `Claim ${name}`, type: TEXT, kind: 'name', text: name });
    if (s.linked) map['/index.html'] = s.lstate.id;
    else for (const f of s.files) {
      const p = pre() + f.path;
      // (Two files alike are one inscription.)
      map[p] = f.found || (seen[f.sha + f.type] = seen[f.sha + f.type] || j.add({ name: p, type: f.type, kind: 'file', bytes: f.bytes }));
      sha[p] = f.sha;
    }
    const d = { p: 'deploy', v: 2, name, entry: s.linked ? '/index.html' : pre() + s.entry, map };
    if (!s.linked) d.sha256 = sha;
    if (s.mounts.length && !s.linked) d.mount = Object.fromEntries(s.mounts.map((m) => [m.prefix, m.id]));
    if (st.mine && st.prev) d.prev = st.prev;
    if (L) d.lib = { title: s.title.trim(), version: s.version.trim() || undefined, license: s.license.trim() || undefined };
    j.json('Deploy', 'site', d, name ? { hold: name } : {});
    return { items: j.items, title: L ? `Library ${s.title.trim()} ${s.version.trim()}`.trim() : name };
  }
  function priceSite() { const j = siteJob(); cost(j ? j.items : []); }

  // ---------------------------------------------------------------- a collection, the matrix way

  // One sheet: row r is layer r, column c its trait c. A manifest names it, and a table says which traits each item has:
  // every item is drawn from the parts, never inscribed as a picture of its own.
  const col = { title: '', supply: 24, seed: '', layers: [], cell: null, launch: false, price: '', per: '3', pay: '' };
  const LAYERS = ['background', 'body', 'eyes', 'mouth', 'hat'];
  function ownIds(svg, p) {
    for (const i of [...new Set([...svg.matchAll(/\bid="([^"]+)"/g)].map((m) => m[1]))].sort((a, b) => b.length - a.length)) {
      const q = i.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      svg = svg.replace(new RegExp(`\\bid="${q}"`, 'g'), () => `id="${p}${i}"`).replace(new RegExp(`url\\(#${q}\\)`, 'g'), () => `url(#${p}${i})`).replace(new RegExp(`href="#${q}"`, 'g'), () => `href="#${p}${i}"`);
    }
    return svg;
  }
  function svgCell(text, px, py, w, h, p, name) {
    const m = text.match(/<svg\b([^>]*)>([\s\S]*)<\/svg>/);
    if (!m) throw new Error(`${name} isn't an SVG`);
    const vb = m[1].match(/viewBox="([^"]+)"/), sw = m[1].match(/width="([\d.]+)/), sh = m[1].match(/height="([\d.]+)/);
    if (!vb && !(sw && sh)) throw new Error(`${name} needs a viewBox (or width and height)`);
    return `<svg x="${px}" y="${py}" width="${w}" height="${h}" viewBox="${vb ? vb[1] : `0 0 ${sw[1]} ${sh[1]}`}">${ownIds(m[2].replace(/<!--[\s\S]*?-->/g, '').trim(), p)}</svg>`;
  }
  function sheetOf() {
    const [w, h] = col.cell, cols = Math.max(...col.layers.map((l) => l.traits.length));
    const out = [`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${cols * w} ${col.layers.length * h}" width="${cols * w}" height="${col.layers.length * h}">`];
    col.layers.forEach((l, r) => l.traits.forEach((t, c) => {
      out.push(`<view id="${esc(l.name)}.${esc(t.name)}" viewBox="${c * w} ${r * h} ${w} ${h}"/>`);
      out.push(t.type === 'image/svg+xml' ? svgCell(new TextDecoder().decode(t.bytes), c * w, r * h, w, h, `r${r}c${c}-`, t.name) : `<image x="${c * w}" y="${r * h}" width="${w}" height="${h}" href="${t.pic}"/>`);
    }));
    return { bytes: enc(out.join('\n') + '\n</svg>'), cols };
  }
  function rng(seed) {
    let h = 1779033703 ^ seed.length;
    for (let i = 0; i < seed.length; i++) { h = Math.imul(h ^ seed.charCodeAt(i), 3432918353); h = (h << 13) | (h >>> 19); }
    let a = h >>> 0;
    return () => { a = (a + 0x6D2B79F5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  }
  /** The items, all different, the same for the same seed. */
  function itemsOf() {
    const r = rng(col.seed || col.title || '1'), seen = new Set(), out = [];
    const most = col.layers.reduce((a, l) => a * (l.traits.length + (l.optional ? 1 : 0)), 1) - (col.layers.every((l) => l.optional) ? 1 : 0);
    if (col.supply > most) throw new Error(`Only ${most.toLocaleString()} different items can be made from these traits: add traits or lower the number.`);
    for (let n = 0; out.length < col.supply; n++) {
      if (n > col.supply * 500) throw new Error(`Only ${out.length} different items came out: add traits or lower the number.`);
      const t = col.layers.map((l) => (l.optional && r() < l.optional ? -1 : Math.floor(r() * l.traits.length))), k = t.join();
      if (t.every((i) => i < 0) || seen.has(k)) continue;
      seen.add(k);
      out.push(t);
    }
    return out;
  }
  function itemPic(t, url, cols) {
    const [w, h] = col.cell;
    return 'data:image/svg+xml;base64,' + b64(enc(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}"><defs><image id="s" href="${url}" width="${cols * w}" height="${col.layers.length * h}"/></defs>${t.map((c, r) => (c < 0 ? '' : `<svg viewBox="${c * w} ${r * h} ${w} ${h}"><use href="#s"/></svg>`)).join('')}</svg>`));
  }
  async function addTraits(l, fs) {
    for (const f of fs) {
      const type = typeOf(f);
      if (!type.startsWith('image/')) continue;
      const bytes = new Uint8Array(await f.arrayBuffer()), pic = `data:${type};base64,${b64(bytes)}`;
      let dims = null;
      if (type === 'image/svg+xml') {
        const vb = new TextDecoder().decode(bytes.slice(0, 2000)).match(/viewBox="\s*[\d.-]+[\s,]+[\d.-]+[\s,]+([\d.]+)[\s,]+([\d.]+)/);
        if (vb && !col.cell) col.cell = [Math.round(+vb[1]), Math.round(+vb[2])];
      } else {
        dims = await new Promise((ok) => { const i = new Image(); i.onload = () => ok([i.naturalWidth, i.naturalHeight]); i.onerror = () => ok(null); i.src = pic; });
        if (!dims) { say('i_msg', `${f.name} can't be read as a picture.`, 'bad'); continue; }
        col.cell = col.cell || dims;
      }
      l.traits.push({ name: f.name.replace(/\.[^.]+$/, ''), type, bytes, pic, dims });
    }
    drawCol();
  }

  let colJob = null;
  function collection() { drawCol(); }
  function drawCol() {
    if (!body()) return;
    if (!col.layers.some((l) => l.traits.length)) col.cell = null;
    colJob = null;
    body().innerHTML = `${walletNote()}<div class="ibox">
      ${how([['What you need.', 'The traits of your items, a folder of pictures for each kind (background, body, eyes …), all the same size and transparent where the layers below show through.'], ['How it is laid out.', 'One sheet holds every trait once, a small manifest describes it, and a table lists what each item is made of. 48 items are then about 24 kB instead of 960 kB.'], ['A launch.', 'With a price set, people can mint the items from Arcade, and the price is paid to you.']])}
      <div class="card mk"><h3>1. The collection</h3><div class="row"><label class="f">Title<input class="in" id="c_title" value="${esc(col.title)}" placeholder="Pond Frogs"></label><label class="f">How many items<input class="in" id="c_n" type="number" min="1" max="10000" value="${col.supply}"></label>
        <label class="f">Seed (change it for another mix)<input class="in" id="c_seed" value="${esc(col.seed)}" placeholder="any word"></label></div></div>
      <div class="card mk"><h3>2. The layers, bottom first</h3>${col.layers.map((l, i) => `<div class="layer"><div class="row"><b>${i + 1}</b><input class="in" data-lname="${i}" value="${esc(l.name)}" style="flex:1"><label class="dim">Empty in <input class="in" type="number" min="0" max="90" data-opt="${i}" value="${Math.round((l.optional || 0) * 100)}" style="width:70px"> % of items</label>
          <button class="btn ghost" data-up="${i}" ${i ? '' : 'disabled'} aria-label="Move down the pile">↑</button><button class="btn ghost" data-lx="${i}">Remove</button></div>
        <div class="traits">${l.traits.map((t, k) => `<figure><img src="${t.pic}" alt=""><figcaption>${esc(t.name)}</figcaption><button data-tx="${i},${k}" aria-label="Remove ${esc(t.name)}">×</button></figure>`).join('')}<button class="btn ghost" data-pics="${i}">+ Pictures</button><input type="file" accept="image/*" multiple hidden data-file="${i}"></div>
        ${new Set(l.traits.concat(...col.layers.map((y) => y.traits)).filter((t) => t.dims).map((t) => t.dims.join())).size > 1 ? '<p class="bad">These pictures aren’t all one size: they would be stretched to fit.</p>' : ''}</div>`).join('')}
        <div><button class="btn ghost" id="c_add">+ Add a layer</button></div></div>
      <div id="c_items"></div>
      <div class="card mk"><h3>4. A launch <span class="dim">(optional)</span></h3><label><input type="checkbox" id="c_launch" ${col.launch ? 'checked' : ''}> Let people mint these items</label>
        ${col.launch ? `<div class="row"><label class="f">Price (${esc(kit.C().unit)})<input class="in" id="c_price" value="${esc(col.price)}" placeholder="0.5"></label><label class="f">Most for one address<input class="in" id="c_per" type="number" min="1" value="${esc(col.per)}"></label><label class="f">Paid to (empty: this wallet)<input class="in mono" id="c_pay" value="${esc(col.pay)}" spellcheck="false"></label></div>` : ''}</div>
      ${kit.toField()}${foot('Inscribe the collection')}</div>`;
    const typed = (id, k, late) => { const e = $(id); if (e) { e.oninput = () => { col[k] = e.value; drawItems(); }; if (late) e.onchange = late; } };
    typed('c_title', 'title'); typed('c_seed', 'seed'); typed('c_price', 'price'); typed('c_per', 'per'); typed('c_pay', 'pay');
    $('c_n').oninput = (e) => { col.supply = Math.min(10000, Math.max(1, Math.floor(+e.target.value) || 1)); drawItems(); };
    $('c_launch').onchange = (e) => { col.launch = e.target.checked; drawCol(); };
    $('c_add').onclick = () => { col.layers.push({ name: LAYERS[col.layers.length] || `layer${col.layers.length + 1}`, traits: [], optional: 0 }); drawCol(); };
    on('[data-lname]', 'oninput', (e) => { col.layers[+e.dataset.lname].name = e.value.trim() || `layer${+e.dataset.lname + 1}`; drawItems(); });
    on('[data-opt]', 'oninput', (e) => { col.layers[+e.dataset.opt].optional = Math.min(0.9, Math.max(0, +e.value / 100 || 0)); drawItems(); });
    on('[data-up]', 'onclick', (e) => { const i = +e.dataset.up; [col.layers[i - 1], col.layers[i]] = [col.layers[i], col.layers[i - 1]]; drawCol(); });
    on('[data-lx]', 'onclick', (e) => { col.layers.splice(+e.dataset.lx, 1); drawCol(); });
    on('[data-tx]', 'onclick', (e) => { const [i, k] = e.dataset.tx.split(','); col.layers[+i].traits.splice(+k, 1); drawCol(); });
    on('[data-pics]', 'onclick', (e) => e.nextElementSibling.click());
    on('[data-file]', 'onchange', (e) => addTraits(col.layers[+e.dataset.file], [...e.files]));
    $('i_go').onclick = () => { if (colJob) send(colJob, false, col.title.trim()); };
    drawItems();
  }

  let itemsT = null;
  function drawItems() { clearTimeout(itemsT); colJob = null; cost([]); itemsT = setTimeout(itemsNow, 250); }
  async function itemsNow() {
    const box = $('c_items');
    if (!box) return;
    if (!col.title.trim() || !col.cell || !col.layers.length || col.layers.some((l) => !l.traits.length)) { box.innerHTML = '<p class="dim">3. Give it a title and every layer some pictures, and your items show here.</p>'; return; }
    const show = (t) => { box.innerHTML = `<div class="error">${esc(t)}</div>`; };
    let sh, its;
    try { sh = sheetOf(); its = itemsOf(); } catch (e) { return show(e.message); }
    if (sh.bytes.length > kit.C().most) return show(`The sheet is ${size(sh.bytes.length)}, and one inscription on ${kit.C().name} holds ${size(kit.C().most)}: use smaller pictures or fewer traits.`);
    const me = kit.chain(), sha = await shaHex(sh.bytes), found = await onChain(sha), j = list();
    const sheet = found || j.add({ name: 'Sheet (every trait once)', type: 'image/svg+xml', kind: 'file', bytes: sh.bytes });
    const man = j.json('Manifest', 'file', { p: 'matrix', v: 1, title: col.title.trim(), cell: col.cell, sheet, cols: sh.cols, sha256: sha, supply: its.length, layers: col.layers.map((l) => ({ name: l.name, traits: l.traits.map((t) => t.name) })) });
    const manAt = j.items.length - 1;
    const table = j.json(`Items table (${its.length})`, 'file', { p: 'matrix-items', v: 1, c: man, t: its });
    let why = '';
    if (col.launch) {
      const price = Math.round(Number(col.price) * 1e8);
      let pay = col.pay.trim();
      if (!pay) pay = (await ask('_ins_info', { chain: me })).wallet.address || '';
      if (!(price > 0)) why = 'Give the launch a price.';
      else if (!pay) why = 'Open your wallet, or give the address the mints are paid to.';
      else {
        const b = { p: 'launch', v: 1, c: man, items: table, supply: its.length, price, pay };
        if (+col.per > 0) b.per = Math.floor(+col.per);
        // A launch counts only after its manifest.
        j.json('Launch', 'launch', b, { after: [manAt] });
      }
    }
    if (kit.chain() !== me || $('c_items') !== box) return;
    const url = 'data:image/svg+xml;base64,' + b64(sh.bytes), all = sh.bytes.length + j.items.reduce((a, i) => a + (i.text ? enc(i.text).length : 0), 0);
    const apart = its.length * col.layers.reduce((a, l) => a + l.traits.reduce((n, t) => n + t.bytes.length, 0) / l.traits.length, 0);
    box.innerHTML = `<div class="card mk"><h3>3. Your ${its.length.toLocaleString()} items</h3><div class="items">${its.slice(0, 24).map((t, n) => `<figure><img src="${itemPic(t, url, sh.cols)}" alt=""><figcaption>#${n + 1}</figcaption></figure>`).join('')}</div>
      <p><b>${size(all)} on the chain</b>${apart > all ? `, instead of about ${size(Math.round(apart))} as separate pictures` : ''}.${found ? ' The sheet is there already and is free.' : ''}</p></div>`;
    if (why) return say('i_msg', why, 'bad');
    say('i_msg', '');
    colJob = j.items;
    cost(j.items);
  }

  // ---------------------------------------------------------------- posts on a coin's feed

  const FEEDS = { doge: 'DogeFeed', dgb: 'DigiFeed', dgbtest: 'DigiFeed testnet', pep: 'PepeFeed', peptest: 'PepeFeed testnet', flop: 'FlopFeed', wjk: 'WojakFeed', shic: 'ShibaFeed' };
  let draft = { text: '', tags: '' };
  async function posts() {
    const ch = kit.chain(), name = FEEDS[ch], unit = kit.C().unit;
    if (!name) { body().innerHTML = `<div class="notice">${esc(kit.C().name)} has no feed. Pick Dogecoin, Pepecoin, DigiByte, Flopcoin, Wojakcoin or Shibacoin above.</div>`; return; }
    body().innerHTML = `${walletNote()}<div class="ibox"><div class="card mk"><h3>New ${esc(name)} post</h3><textarea class="in" id="p_text" maxlength="3000" style="font-family:inherit;font-size:15px" placeholder="Say something on ${esc(name)}…">${esc(draft.text)}</textarea>
      <input class="in" id="p_tags" placeholder="Tags, with spaces between (optional)" value="${esc(draft.tags)}"><p class="dim">0.1 ${esc(unit)} to the arcade that stamps it, and the network fee. You approve the exact cost first. A post is public and permanent.</p>
      <div class="row"><button class="btn" id="p_go">Post</button><span id="i_msg" role="status"></span></div></div><h3>Latest on ${esc(name)}</h3><div id="p_list"><div class="loading">Reading from the mesh…</div></div></div>`;
    $('p_text').oninput = (e) => { draft.text = e.target.value; };
    $('p_tags').oninput = (e) => { draft.tags = e.target.value; };
    $('p_go').onclick = async (e) => {
      if (!draft.text.trim()) return say('i_msg', 'Write something first.', 'bad');
      if (await go(e.target, 'i_msg', '_ins_post', { text: draft.text, tags: draft.tags.split(/\s+/).filter(Boolean) })) { draft = { text: '', tags: '' }; $('p_text').value = $('p_tags').value = ''; }
    };
    const box = $('p_list');
    let next = null;
    const more = async () => {
      let r;
      try { r = await x(ch, 'explorer.dogefeed', Object.assign({ limit: 30 }, next ? { cursor: next } : {})); } catch (e) { if (!next) box.innerHTML = fail(e, 'The feed'); return; }
      if ($('p_list') !== box) return;
      const a = r.activity || r, its = a.items || [];
      if (!next) box.innerHTML = its.length ? '' : `<div class="dim">No ${esc(name)} posts yet.</div>`;
      its.forEach((v) => box.append(card(v, unit)));
      next = a.next || null;
      if (next) { const b = make('button', { className: 'btn ghost', textContent: 'Show more', onclick: () => { b.remove(); more(); } }); box.append(b); }
    };
    more();
  }
  /** Asks the browser to send; true once approved. */
  async function go(b, at, what, req) {
    b.disabled = true;
    const put = (t, c) => (typeof at === 'string' ? say(at, t, c) : Object.assign(at, { className: c || 'dim', textContent: t }));
    put('Getting it ready, then asking you to approve at the right…');
    try { await ask(what, req); put('Sent. It shows here once it is in a block (see Jobs).', 'good'); return true; } catch (e) { put(e.message === 'the user said no' ? 'Not approved: nothing was sent.' : e.message, 'bad'); return false; } finally { b.disabled = false; }
  }
  function card(v, unit) {
    const id = String(v.inscription || v.txid || ''), n = v.counts || {}, who = v.account_handle || v.handle, a = String(v.account || v.author || '');
    const e = make('div', { className: 'card post' }), post = ['post', 'comment', 'quote'].includes(v.type) && /^[0-9a-f]{64}i\d+$/.test(id);
    const pics = (Array.isArray(v.media) ? v.media : []).filter((m) => /^[0-9a-f]{64}i\d+$/.test(String(m))).slice(0, 4);
    e.innerHTML = `<div class="h"><span>${who ? `<b>@${esc(who)}</b>` : `<span class="mono">${esc(short(a, 6))}</span>`} <span class="dim">${esc(v.type === 'comment' ? 'replied' : v.type === 'post' ? '' : v.type)}</span></span><span class="dim">${v.height ? 'block ' + Number(v.height).toLocaleString() : ''}</span></div>
      ${v.text ? `<div class="t">${esc(v.text)}</div>` : ''}${pics.map((m) => `<img src="/content/${m}" loading="lazy" alt="">`).join('')}
      ${v.valid === false ? `<div class="dim">Not confirmed as genuine by this arcade: ${esc(v.reason || '')}</div>` : ''}
      ${post ? `<div class="row"><button class="btn ghost" data-a="like">Like ${+n.likes || ''}</button><button class="btn ghost" data-a="reply">Reply ${+n.comments || ''}</button><button class="btn ghost" data-a="tip">Tip</button></div><div class="act"></div>` : ''}`;
    e.querySelectorAll('[data-a]').forEach((b) => { b.onclick = () => {
      const k = b.dataset.a, box = e.querySelector('.act');
      box.innerHTML = `<div class="row">${k === 'like' ? `<span>A like costs 1 ${esc(unit)} in all, most of it to who wrote this.</span>` : k === 'tip' ? `<input class="in" style="width:160px" placeholder="${esc(unit)}, e.g. 5" aria-label="Amount">` : '<textarea class="in" style="font-family:inherit" placeholder="Your reply" aria-label="Your reply"></textarea>'}
        <button class="btn">${k === 'like' ? 'Like' : k === 'tip' ? 'Tip' : `Reply (1 ${esc(unit)} in all)`}</button></div><div class="m" role="status"></div>`;
      const f = box.querySelector('.in'), m = box.querySelector('.m');
      if (f) f.focus();
      box.querySelector('.btn').onclick = (ev) => {
        const t = f ? f.value.trim() : '';
        if (f && !t) return;
        go(ev.target, m, k === 'reply' ? '_ins_post' : '_ins_act', k === 'reply' ? { text: t, reply: id } : { op: k, target: id, amount: t });
      };
    }; });
    return e;
  }

  return { site, collection, posts };
};
