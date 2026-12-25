// What the "i" at the top right of an on-chain page opens (web3/provider.js draws it): the inscription's details, as the
// explorer gives them, in the side panel.
'use strict';

let I = { key: '', busy: false, v: null, err: '', names: [] };

/** What inscription a page is: {chain, id} or {chain, name}; null when it is none. */
function inscriptionOf(url) {
  if (!url || !url.startsWith(W3)) return null;
  const u = new URL(url), p = decodeURIComponent(u.pathname), t = cur();
  let m;
  if ((m = p.match(/^\/site\/([^/]+)\/([^/]+)/))) return { chain: m[1], name: m[2] };
  if ((m = p.match(/^\/_\/inscription\/([^/]+)/))) return { chain: u.searchParams.get('chain') || 'doge', id: m[1] };
  if ((m = p.match(/^(?:\/_)?\/app\/([^/]+)\/([^/]+)/))) return { chain: m[1], id: m[2] };
  if ((m = p.match(/^\/content\/([^/]+)/))) return { chain: (t && t.chain) || 'doge', id: m[1] };
  return null;
}

function openInfo() {
  const on = S.side === 'info';
  S.side = on ? null : 'info';
  if (!on) { I.key = ''; loadInfo(); }
  render();
}

/** The details of the page in front (again when it changes while the panel is open). */
async function loadInfo() {
  const what = inscriptionOf(cur() && cur().url), key = JSON.stringify(what);
  if (I.key === key) return;
  const i = (I = { key, what, busy: !!what, v: null, err: '', names: [], coll: [] });
  if (!what) return renderSide();
  renderSide();
  const x = (cmd, req) => invoke('mesh_x', { chain: what.chain, cmd, req });
  try {
    let id = what.id;
    if (!id) {
      const n = await x('explorer.name', { name: what.name });
      i.names = n.readings || [];
      if (!i.names.length) throw `No inscription holds ${what.name} on ${chainOf(what.chain).name}.`;
      id = i.names[0].id;
    }
    const arc = /^arc/.test(what.chain);
    if (!arc && /^[0-9a-f]{64}$/i.test(id)) id += 'i0';
    const v = await x(arc ? 'explorer.ledger_inscription' : 'explorer.inscription', { id });
    // (The ARCADE chain's own names for the same things.)
    i.v = arc ? Object.assign({}, v, { id: v.txid, n: v.number, ct: v.content_type, size: v.content_len, h: v.block_height, txs: [v.txid], pieces: v.chunks }) : v;
  } catch (e) { i.err = String(e); }
  i.busy = false;
  if (i !== I) return;
  renderSide();
  if (i.v && !/^arc/.test(what.chain)) x('explorer.collection_of', { id: i.v.id }).then((c) => { i.coll = (c && c.collections) || []; if (i === I) renderSide(); }, () => {});
}

function infoHtml() {
  const w = I.what, v = I.v, head = (t) => `<div class="sh"><h2>${t}</h2></div>`;
  if (!w) return `${head('Inscription')}<div class="muted">This page isn't an inscription. Open an on-chain site, an app or an inscription in Web3 to see its details here.</div>`;
  const c = chainOf(w.chain), coin = `<div class="icoin">${coinImg(c.key)}<span>${esc(c.name)}${w.name ? ` · <b>${esc(w.name)}</b>` : ''}</span></div>`;
  if (!v) return `${head('Inscription')}${coin}${I.err ? `<div class="err">${esc(I.err)}</div><button class="btn grey" data-act="iload">Try again</button>` : '<div class="muted">Reading its details from the mesh…</div>'}`;
  const num = (n) => Number(n).toLocaleString('en-US');
  const go = (path, t, cls) => `<a class="${cls || ''}" data-act="igo" data-u="${esc(path)}">${esc(t)}</a>`;
  const k = encodeURIComponent(w.chain), short = (s) => (s.length > 26 ? s.slice(0, 14) + '…' + s.slice(-8) : s);
  const copy = (t) => ` <a data-act="icopy" data-u="${esc(t)}" title="Copy">copy</a>`;
  const person = (a, tag) => `${tag ? `${go(`/_/address/${k}/${a}`, '@' + tag, 'gold')}<br>` : ''}${go(`/_/address/${k}/${a}`, a, 'mono')}${copy(a)}`;
  const ins = (id) => go(`/_/inscription/${encodeURIComponent(id)}?chain=${k}`, short(id), 'mono');
  const tx = (t) => go(`/_/tx/${k}/${t}`, short(t), 'mono') + copy(t);
  const txs = v.txs || [], date = v.time ? new Date(v.time * 1000).toLocaleString([], { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' }) : '';
  const rows = [
    ['Id', `<span class="mono">${esc(v.id)}</span>${copy(v.id)}`],
    I.coll.length && ['In collection', I.coll.map((x) => esc(x.number != null ? `${x.name} #${num(x.number)}` : x.name)).join(' · ')],
    w.name && ['Part of', `<b>${esc(w.name)}</b>`],
    ['Holder', v.owner ? person(v.owner, v.owner_tag) : `<span class="muted">${v.burned != null ? `burned at block ${num(v.burned)}` : 'not known'}</span>`],
    v.creator && v.creator !== v.owner && ['Made by', person(v.creator, v.creator_tag)],
    v.at && ['Location', `${go(`/_/tx/${k}/${String(v.at).split(':')[0]}`, short(v.at), 'mono')}${copy(v.at)}`],
    v.h != null && ['Inscribed', `${go(`/_/block/${k}/${v.h}`, 'block ' + num(v.h))}${date ? `<br><span class="muted">${esc(date)}</span>` : ''}`],
    ['Content type', esc(v.ct || 'none')],
    v.size != null && ['Size', `${num(v.size)} bytes${v.pieces ? ` · ${num(v.pieces)} piece${+v.pieces === 1 ? '' : 's'}` : ''}`],
    v.proto && ['Protocol', esc(v.proto)],
    v.delegate && ['Delegate', ins(v.delegate)],
    v.parent && ['Parent', ins(v.parent)],
    v.re && ['Reinscription', 'yes'],
    txs.length && ['Reveal', tx(txs[txs.length - 1])],
  ].filter(Boolean);
  // (A name can be read two ways by the old and new rules: the other holder is said.)
  const other = I.names.slice(1).filter((n) => n.id !== v.id);
  return `${head('Inscription')}<div class="inum">${v.n != null ? num(v.n) : '—'}</div>${coin}
    <table class="itab">${rows.map(([a, b]) => `<tr><th>${a}</th><td>${b}</td></tr>`).join('')}</table>
    ${other.length ? `<div class="muted">By another reading of the name rules ${esc(w.name)} is inscription ${other.map((n) => ins(n.id)).join(', ')}.</div>` : ''}
    <button class="btn grey full" data-act="igo" data-u="/_/inscription/${encodeURIComponent(v.id)}?chain=${k}">See the inscription on its own</button>`;
}

const IACTS = {
  iload() { I.key = ''; loadInfo(); },
  igo(d) { newTab(W3 + d.u, { mode: 'web3' }); },
  icopy(d) { navigator.clipboard.writeText(d.u).then(() => toast('Copied'), () => toast('It could not be copied')); },
};
IACTS.setdefault = setDefault;
