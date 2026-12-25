// The explorer's tabs on the Web3 home page (Arcade V1's Explorer has the same): blocks, mempool, rich list, inscriptions,
// collections, tokens and dunes, names, maps, DogeFeed and the arcade ledger, of the chain picked. The home page itself is
// the Overview. All of it is read over the mesh (page.js `x`).
'use strict';

const EXPLORE = (() => {
  // [tab, its name, the index it is read from (any of them)]
  const TABS = [['home', 'Overview'], ['blocks', 'Blocks'], ['mempool', 'Mempool'], ['rich', 'Rich list', 'addresses'], ['inscriptions', 'Inscriptions', 'ord'],
    ['collections', 'Collections', 'collections'], ['tokens', 'Tokens', 'tokens|dunes'], ['names', 'Names', 'names'], ['maps', 'Maps', 'maps'],
    ['dogefeed', 'DogeFeed', 'dogefeed'], ['ledger', 'Arcade ledger', 'ledger']];
  // The same feed, written by arcades on other chains.
  const FEEDS = { doge: 'DogeFeed', dgb: 'DigiFeed', dgbtest: 'DigiFeed', pep: 'PepeFeed', peptest: 'PepeFeed', flop: 'FlopFeed', wjk: 'WojakFeed', shic: 'ShibaFeed' };
  const TYPES = [['', 'All'], ['image', 'Images'], ['svg', 'SVG'], ['text', 'Text'], ['html', 'HTML'], ['json', 'JSON'], ['audio', 'Audio'], ['video', 'Video'], ['model', '3D'], ['other', 'Other']];
  const OPS = [['', 'All'], ['post', 'Posts'], ['comment', 'Comments'], ['quote', 'Quotes'], ['like', 'Likes'], ['branch', 'Branches'], ['follow', 'Follows'], ['tip', 'Tips'], ['reveal', 'Reveals'], ['delete', 'Deletes'], ['edit', 'Edits']];
  const e = encodeURIComponent;
  const num = (n) => (n == null ? '—' : Number(n).toLocaleString());
  const none = (t) => `<div class="card dim">${t}</div>`;
  const page = () => Math.max(1, Math.floor(+params.get('p')) || 1);
  const insLink = (chain, id, text) => link(`/_/inscription/${e(id)}?chain=${e(chain)}`, text);
  const who = (chain, a, tag) => (a ? (tag ? `<a class="gold" href="/_/address/${e(chain)}/${e(a)}">@${esc(tag)}</a> ` : '') + addrLink(chain, a) : '<span class="dim">—</span>');
  /** This page with something in its address changed ('' takes it out). */
  function at(change) {
    const q = new URLSearchParams(location.search);
    for (const k in change) if (change[k] === '' || change[k] == null) q.delete(k); else q.set(k, change[k]);
    return location.pathname + '?' + q;
  }
  const chips = (key, list, now, also) => `<div class="chips xchips">${list.map(([k, t]) => `<a class="${k === now ? 'on' : ''}" href="${esc(at({ [key]: k, p: '', ...also }))}">${t}</a>`).join('')}</div>`;
  const table = (head, rows) => `<div class="card xtab"><table><tr>${head.map(([t, n]) => `<th class="${n ? 'num' : ''}">${t}</th>`).join('')}</tr>${rows.map((r) => `<tr>${r.map((c, i) => `<td class="${head[i][1] ? 'num' : ''}">${c}</td>`).join('')}</tr>`).join('')}</table></div>`;
  function pager(total, size) {
    const last = Math.max(1, Math.ceil((total || 0) / size)), p = page();
    if (last < 2) return '';
    const b = (to, t, on) => (on ? `<a class="btn ghost" href="${esc(at({ p: to > 1 ? to : '' }))}">${t}</a>` : `<span class="btn ghost off">${t}</span>`);
    return `<form class="pager" data-last="${last}">${b(1, '« First', p > 1)}${b(p - 1, '‹ Previous', p > 1)}<span>Page <input name="p" value="${p}" inputmode="numeric" aria-label="Page"> of ${num(last)}</span>${b(p + 1, 'Next ›', p < last)}${b(last, 'Last »', p < last)}</form>`;
  }
  document.addEventListener('submit', (ev) => {
    if (!ev.target.matches('.pager')) return;
    ev.preventDefault();
    const n = Math.floor(+ev.target.p.value.replace(/[^\d]/g, ''));
    if (n) location.href = at({ p: Math.min(n, +ev.target.dataset.last) });
  });

  // ---------------------------------------------------------------- the row of tabs

  /** The lists there are of a chain: those arcades are known to keep, and those this one tells of. */
  const lists = (chain, s) => [...new Set([...((ARC.of(chain) || {}).ix || '').split(' '), ...((s && s.indexes) || []), ...((s && s.mesh_indexes) || [])].filter(Boolean))];
  /** The chain's tabs: those whose index some arcade keeps (`s`: the chain's summary, once it is here). */
  function tabs(chain, now, s) {
    const key = 'ix:' + chain;
    let ix = null;
    if (s) {
      ix = lists(chain, s);
      try { sessionStorage.setItem(key, JSON.stringify(ix)); } catch (x) { /* asked again next time */ }
    } else {
      try { ix = JSON.parse(sessionStorage.getItem(key)); } catch (x) { /* not known yet */ }
    }
    ix = ix || lists(chain);
    const show = TABS.filter(([k, , need]) => k === now || !need || (need.split('|').some((n) => ix.includes(n))));
    return show.map(([k, t]) => `<a class="${k === now ? 'on' : ''}" href="/?chain=${e(chain)}${k === 'home' ? '' : '&tab=' + k}">${k === 'dogefeed' ? FEEDS[chain] || t : t}</a>`).join('');
  }
  const known = (k) => TABS.some((t) => t[0] === k);

  // ---------------------------------------------------------------- each tab

  const VIEWS = {
    async blocks(chain) {
      const size = 25, r = await x(chain, 'explorer.blocks', { offset: (page() - 1) * size, limit: size });
      const list = r.items || r, tip = r.as_of ? r.as_of.height : list[0] ? list[0].height : 0;
      const txs = list.some((b) => b.txs != null), ins = list.some((b) => b.inscriptions != null);
      if (!list.length) return none('The arcade answering doesn’t keep blocks this old.') + pager(tip + 1, size);
      return pager(tip + 1, size) + table([['Height'], ['Hash'], ['Time'], ...(txs ? [['Transactions', 1]] : []), ...(ins ? [['Inscriptions', 1]] : [])],
        list.map((b) => [link(`/_/block/${e(chain)}/${b.height}`, num(b.height)), `<span class="mono dim">${esc(short(b.hash, 10))}</span>`, when(b.time), ...(txs ? [num(b.txs)] : []), ...(ins ? [num(b.inscriptions)] : [])])) + pager(tip + 1, size);
    },
    async mempool(chain) {
      const m = await x(chain, 'explorer.mempool', {}), list = m.txs || [], dec = m.decimals;
      const fee = list.some((t) => t.out == null);
      return `<h2>${num(m.count != null ? m.count : list.length)} waiting for a block</h2>` + (list.length
        ? table([['Transaction'], ['Seen'], [fee ? 'Fee' : 'Value', 1], ['Size', 1], ['Kind']], list.slice(0, 500).map((t) => [txLink(chain, t.txid), when(t.seen), t.out != null ? amount(t.out, dec) : t.fee != null ? amount(t.fee, dec) : '', t.size != null ? num(t.size) + ' B' : '', t.kind ? `<span class="pill">${esc(t.kind)}</span>` : '']))
        : none('No transactions are waiting right now.'))
        + ((m.pending_tags || []).length ? `<p class="dim">@names waiting for a block: ${m.pending_tags.map((t) => '@' + esc(t.tag || t)).join(', ')}</p>` : '');
    },
    async rich(chain) {
      const size = 50, r = await x(chain, 'explorer.richlist', { offset: (page() - 1) * size, limit: size });
      if (!(r.rows || []).length) return none(r.building ? 'The first rich list is being added up: it shows here in a few minutes.' : 'No address holds any yet.');
      const listed = r.listed || r.rows.length;
      return `<p class="dim">${[r.holders != null && num(r.holders) + ' addresses hold ' + esc(chainName(chain)), r.total != null && amount(r.total) + ' ' + esc(r.unit || '') + ' in all', r.height != null && 'as of block ' + num(r.height)].filter(Boolean).join(' · ')}</p>`
        + pager(listed, size) + table([['#', 1], ['Address'], ['Balance', 1], ['Share', 1], ['Coins', 1]], r.rows.map((v) => [num(v.rank), v.address ? who(chain, v.address, v.tag) : '<span class="dim">a script no address names</span>', amount(v.balance) + ' ' + esc(r.unit || ''), pct(v.share), num(v.utxos != null ? v.utxos : v.coins)])) + pager(listed, size);
    },
    async inscriptions(chain, $count) {
      const type = TYPES.some((t) => t[0] === params.get('type')) ? params.get('type') : '';
      const size = type === 'html' ? 12 : 36;
      let total, r;
      if (type) {
        r = await x(chain, 'explorer.inscriptions', { type, offset: (page() - 1) * size, n: size });
        total = r.type_total != null ? r.type_total : (page() - 1) * size + r.items.length + (r.items.length === size ? 1 : 0);
      } else {
        total = (await x(chain, 'explorer.inscriptions', { n: 1 })).total;
        r = await x(chain, 'explorer.inscriptions', { before: Math.max(0, total - (page() - 1) * size), n: size });
      }
      // How many there are of each type comes after the page.
      x(chain, 'explorer.inscription_types', {}).then((c) => {
        const box = document.querySelector('.xchips');
        if (box) [...box.children].forEach((a, i) => { const k = TYPES[i][0], n = k ? (c.types || {})[k] : c.total; if (n != null) a.textContent = `${TYPES[i][1]} · ${num(n)}${c.counting && k ? '+' : ''}`; });
      }, () => {});
      return chips('type', TYPES, type) + pager(total, size) + (r.items.length ? `<div class="grid">${r.items.map((i) => insCard(i, chain)).join('')}</div>` : none('None.')) + pager(total, size);
    },
    async collections(chain) {
      const size = 24, sort = params.get('sort') || '';
      const r = await x(chain, 'explorer.collections', { sort: sort || 'newest', offset: (page() - 1) * size, n: size });
      return chips('sort', [['', 'Newest'], ['oldest', 'Oldest'], ['name', 'Name'], ['size', 'Size']], sort) + (r.note ? `<p class="dim">${esc(r.reading ? 'Still reading: ' : '')}${esc(r.note)}</p>` : '') + pager(r.total, size)
        + (r.items.length ? `<div class="grid">${r.items.map((c) => collCard(chain, c)).join('')}</div>` : none('No collections on this chain yet.')) + pager(r.total, size);
    },
    async tokens(chain) {
      const s = await summary(chain).catch(() => ({})), ix = lists(chain, s);
      const both = ix.includes('tokens') && ix.includes('dunes'), dunes = params.get('sub') === 'dunes' || (!ix.includes('tokens') && ix.includes('dunes'));
      const top = (proto) => (both ? chips('sub', [['', esc(String(proto || s.protocol || 'tokens').toUpperCase())], ['dunes', 'Dunes']], dunes ? 'dunes' : '', { len: '' }) : '');
      if (dunes) {
        const size = 25, r = await x(chain, 'explorer.dunes', { offset: (page() - 1) * size, n: size });
        return top() + `<h2>${num(r.total)} dunes</h2>` + pager(r.total, size) + (r.items.length ? table([['Dune'], ['Id'], ['Supply', 1], ['Mints', 1], ['Holders', 1], ['Mint']], r.items.map((d) => [
          `<a href="/_/dune/${e(chain)}/${e(d.id)}"><b>${esc(d.spaced_name || d.name || d.id)}</b>${d.symbol ? ' ' + esc(d.symbol) : ''}</a>`, `<span class="mono dim">${esc(d.id)}</span>`, amount(d.supply, d.divisibility || 0),
          num(d.mints) + (d.terms && d.terms.cap ? ' / ' + num(d.terms.cap) : ''), num(d.holders), d.mint_open ? '<span class="pill gold">open</span>' : `<span class="dim">${d.terms ? 'closed' : '—'}</span>`])) : none('No dunes etched yet.')) + pager(r.total, size);
      }
      const size = 50, len = +params.get('len') || 0;
      const r = await x(chain, 'explorer.tokens', { offset: (page() - 1) * size, n: size, ...(len ? { bytes: len } : {}) });
      const items = len ? r.items.filter((t) => new TextEncoder().encode(t.shown || t.tick).length === len) : r.items;
      const total = len ? (page() - 1) * size + items.length + (r.items.length === size ? 1 : 0) : r.total;
      return top(r.protocol) + (chain === 'doge' ? chips('len', [['', 'Any length'], ...[1, 2, 3, 4, 5, 6].map((n) => [String(n), n + (n > 1 ? ' letters' : ' letter')])], len ? String(len) : '') : '')
        + (len ? '' : `<h2>${num(r.total)} tokens</h2>`) + pager(total, size) + (items.length ? table([['Tick'], ['Deployer'], ['Minted', 1], ['Supply', 1], ['Done', 1], ['Block', 1]], items.map((t) => [
          `<a href="/_/token/${e(chain)}/${e(t.tick)}"><b>${esc(t.shown || t.tick)}</b></a>`, addrLink(chain, t.deployer), amount(t.minted, t.dec), amount(t.supply, t.dec), done(t), t.h != null ? link(`/_/block/${e(chain)}/${t.h}`, num(t.h)) : ''])) : none('No tokens here.')) + pager(total, size);
    },
    async names(chain) {
      const size = 50, r = await x(chain, 'explorer.names', { offset: (page() - 1) * size, n: size }), total = r.total != null ? r.total : (r.counts || [0])[0];
      return `<h2>${num(total)} names</h2>` + pager(total, size) + (r.items.length ? table([['Name'], ['Inscription', 1]], r.items.map((v) => [link(sitePath(v.name, '', chain), v.name), insLink(chain, v.id || v.number, '#' + num(v.number))])) : none('No names are listed on this chain yet.')) + pager(total, size);
    },
    async maps(chain) {
      const size = 50, r = await x(chain, 'explorer.maps', { offset: (page() - 1) * size, n: size }), total = r.total != null ? r.total : r.items.length;
      return `<h2>${num(total)} block maps</h2><p class="dim">A claim on a block: the first inscription that says its number and the map's name holds it.</p>` + pager(total, size)
        + (r.items.length ? table([['Claim'], ['Block', 1], ['Inscription', 1]], r.items.map((v) => { const b = String(v.claim).split('.')[0]; return [`<b>${esc(v.claim)}</b>`, /^\d+$/.test(b) ? link(`/_/block/${e(chain)}/${b}`, num(b)) : '', insLink(chain, v.id || v.number, '#' + num(v.number))]; })) : none('No block maps claimed yet.')) + pager(total, size);
    },
    async dogefeed(chain, $ov) {
      const type = OPS.some((o) => o[0] === params.get('type')) ? params.get('type') : '';
      const ask = (cursor) => x(chain, 'explorer.dogefeed', { limit: 30, ...(type ? { type } : {}), ...(cursor ? { cursor } : {}) });
      let r = await ask();
      setTimeout(() => {
        const b = document.getElementById('more');
        if (b) b.onclick = async () => {
          b.disabled = true;
          try { r = await ask(r.next); document.getElementById('feed').insertAdjacentHTML('beforeend', r.items.map((v) => record(chain, v)).join('')); } catch (err) { b.insertAdjacentHTML('afterend', fail(err)); }
          b.disabled = false;
          b.hidden = !r.next;
        };
      });
      return `<p class="dim">${esc(FEEDS[chain] || 'DogeFeed')}: posts, replies, likes, follows and tips kept on ${esc(chainName(chain))}, each checked by its author's signature.</p>` + chips('type', OPS, type)
        + `<div id="feed">${r.items.map((v) => record(chain, v)).join('') || none('Nothing here yet.')}</div>` + (r.next ? '<button class="btn ghost" id="more">Load more</button>' : '');
    },
    async ledger(chain) {
      const sub = params.get('sub') || '', top = chips('sub', [['', 'Overview'], ['tokens', 'Tokens'], ['inscriptions', 'Inscriptions']], sub);
      if (sub === 'tokens') {
        const size = 50, r = await x(chain, 'explorer.ledger_tokens', { offset: (page() - 1) * size, n: size });
        return top + `<h2>${num(r.total)} arcade tokens</h2>` + pager(r.total, size) + ledgerTokens(chain, r.items) + pager(r.total, size);
      }
      if (sub === 'inscriptions') {
        const size = 36, total = (await x(chain, 'explorer.ledger_inscriptions', { n: 1 })).total;
        const r = await x(chain, 'explorer.ledger_inscriptions', { before: Math.max(0, total - (page() - 1) * size), n: size });
        return top + `<h2>${num(total)} arcade inscriptions</h2>` + pager(total, size) + ledgerGrid(chain, r.items) + pager(total, size);
      }
      const l = await x(chain, 'explorer.ledger', {});
      return top + `<div class="stats">${[['Arcade tokens', l.tokens], ['Arcade inscriptions', l.inscriptions], ['Collections', l.collections], ['@names', l.tags], ['Orders', l.orders], ['Trades', l.trades]].map(([k, v]) => `<div class="stat"><div class="k">${k}</div><div class="v">${num(v)}</div></div>`).join('')}</div>
        <p class="dim">Arcade's own tokens and inscriptions on ${esc(chainName(chain))}${/^arc/.test(chain) ? '' : ', apart from its Doginals and Ordinals'}. Read to block ${num(l.indexed_to)}.</p>`
        + ((l.token_rows || []).length ? '<h2>Newest arcade tokens</h2>' + ledgerTokens(chain, l.token_rows) : '') + '<h2>Newest arcade inscriptions</h2>' + ledgerGrid(chain, l.latest || []);
    },
  };

  // ---------------------------------------------------------------- the front page's share of the tabs

  const pct = (v) => (v * 100 >= 0.01 ? (v * 100).toFixed(2) + '%' : '&lt;0.01%');
  const asked = new Set();
  /** The chain's lists on its front page, one after another (arcades answer a link's questions in turn). `put(part, html)`;
   *  `all(tab, title)`: a heading with the way to the whole list; `rich(list)`: the rich list, for the numbers at the top. */
  // The classic overview's lists: tables, as before the lanes.
  async function frontClassic(chain, s, put, all, rich) {
    const ix = lists(chain, s), few = (h) => `<div class="card">${h}</div>`;
    const rows = (l) => few(`<table>${l.map((r) => `<tr>${r.map((c, i) => `<td class="${i && i === r.length - 1 ? 'num' : ''}">${c}</td>`).join('')}</tr>`).join('')}</table>`);
    // (What waits is asked each time; the rest once, while the page is open.)
    const part = async (k, need, f, again) => {
      if ((need && !ix.includes(need)) || (!again && asked.has(k))) return;
      try { const h = await f(); put(k, h || ''); asked.add(k); } catch (err) { /* no arcade gives it just now: the page goes without */ }
    };
    await part('rich', 'addresses', async () => {
      const r = await x(chain, 'explorer.richlist', { limit: 10 }), l = (r.rows || []).slice(0, 10);
      if (!l.length) return '';
      r.decimals = s.decimals;
      rich(r);
      const top = Math.max(...l.map((v) => v.share || 0)) || 1;
      return all('rich', 'Rich list') + few(`<table class="rich">${l.map((v) => `<tr><td class="rank">${num(v.rank)}</td><td>${v.address ? (v.tag ? `<a class="gold" href="/_/address/${e(chain)}/${e(v.address)}">@${esc(v.tag)}</a>` : link(`/_/address/${e(chain)}/${e(v.address)}`, short(v.address, 7))) : '<span class="dim">a script no address names</span>'}<i class="bar"><i style="width:${Math.max(1, (v.share || 0) / top * 100).toFixed(1)}%"></i></i></td><td class="num">${amount(v.balance, s.decimals).split('.')[0]}<small>${pct(v.share || 0)}</small></td></tr>`).join('')}</table>`);
    });
    await part('waiting', null, async () => {
      const m = await x(chain, 'explorer.mempool', {}), l = (m.txs || []).slice(0, 8);
      return l.length ? all('mempool', 'Waiting for a block') + rows(l.map((t) => [link(`/_/tx/${e(chain)}/${e(t.txid)}`, short(t.txid, 7)), t.kind ? `<span class="pill">${esc(t.kind)}</span>` : '', t.out != null ? amount(t.out, m.decimals) : t.fee != null ? 'fee ' + amount(t.fee, m.decimals) : ''])) : '';
    }, true);
    await part('dunes', 'dunes', async () => {
      const l = (await x(chain, 'explorer.dunes', { n: 8 })).items || [];
      return l.length ? all('tokens&sub=dunes', 'New dunes') + rows(l.slice(0, 8).map((d) => [`<a href="/_/dune/${e(chain)}/${e(d.id)}"><b>${esc(d.spaced_name || d.name || d.id)}</b>${d.symbol ? ' ' + esc(d.symbol) : ''}</a>`, d.mint_open ? '<span class="pill gold">mint open</span>' : '', num(d.holders) + (d.holders === 1 ? ' holder' : ' holders')])) : '';
    });
    await part('kinds', 'ord', async () => {
      const c = await x(chain, 'explorer.inscription_types', {}), l = TYPES.filter(([k]) => k && (c.types || {})[k]).map(([k, t]) => [k, t, c.types[k]]).sort((a, b) => b[2] - a[2]);
      return l.length ? all('inscriptions', 'Kinds of inscription') + rows(l.map(([k, t, n]) => [`<a href="/?chain=${e(chain)}&tab=inscriptions&type=${k}">${t}</a>`, num(n)])) : '';
    });
    await part('maps', 'maps', async () => {
      const r = await x(chain, 'explorer.maps', { n: 8 }), l = (r.items || []).slice(0, 8);
      return l.length ? all('maps', 'New block maps') + rows(l.map((v) => [`<b>${esc(v.claim)}</b>`, insLink(chain, v.id || v.number, '#' + num(v.number))])) : '';
    });
    await part('colls', 'collections', async () => {
      const r = await x(chain, 'explorer.collections', { sort: 'newest', n: 6 }), l = (r.items || []).slice(0, 6);
      return l.length ? all('collections', 'Collections') + `<div class="grid">${l.map((c) => collCard(chain, c)).join('')}</div>` : '';
    });
    await part('feed', 'dogefeed', async () => {
      const l = ((await x(chain, 'explorer.dogefeed', { limit: 4, type: 'post' })).items || []).slice(0, 4);
      return l.length ? all('dogefeed', esc(FEEDS[chain] || 'DogeFeed')) + l.map((v) => record(chain, v)).join('') : '';
    });
  }
  async function front(chain, s, put, all, rich) {
    if (CLASSIC) return frontClassic(chain, s, put, all, rich);
    const ix = lists(chain, s);
    // (What waits is asked each time; the rest once, while the page is open.)
    const part = async (k, need, f, again) => {
      if ((need && !ix.includes(need)) || (!again && asked.has(k))) return;
      try { const h = await f(); put(k, h || ''); asked.add(k); } catch (err) { /* no arcade gives it just now: the page goes without */ }
    };
    await part('rich', 'addresses', async () => {
      const r = await x(chain, 'explorer.richlist', { limit: 12 }), l = (r.rows || []).slice(0, 12);
      if (!l.length) return '';
      r.decimals = s.decimals;
      rich(r);
      const top = Math.max(...l.map((v) => v.share || 0)) || 1;
      return all('rich', 'Rich list') + lane(l.map((v) => `<a class="tile rich${v.rank <= 3 ? ' podium r' + v.rank : ''}" href="${v.address ? `/_/address/${e(chain)}/${e(v.address)}` : `/?chain=${e(chain)}&tab=rich`}"><span class="rank">#${num(v.rank)}</span><b>${v.address ? (v.tag ? '@' + esc(v.tag) : esc(short(v.address, 6))) : 'a script'}</b><span class="v">${amount(v.balance, s.decimals).split('.')[0]}</span><i class="bar"><i style="width:${Math.max(1, (v.share || 0) / top * 100).toFixed(1)}%"></i></i><small>${pct(v.share || 0)} of all</small></a>`));
    });
    await part('waiting', null, async () => {
      const m = await x(chain, 'explorer.mempool', {}), l = (m.txs || []).slice(0, 16);
      // (Waiting for a block: dashed, breathing, swiped sideways like the blocks.)
      return l.length ? all('mempool', 'Waiting for a block') + `<div class="lane still blocks pending"><div class="track">${l.map((t) => `<a class="blk wait" href="/_/tx/${e(chain)}/${e(t.txid)}"><span class="cube"><span class="ctop"></span><span class="cside"></span><span class="face"><b>${esc(t.txid.slice(0, 4) + '…' + t.txid.slice(-4))}</b>${t.kind ? `<span class="pill">${esc(t.kind)}</span>` : ''}<span>${t.out != null ? amount(t.out, m.decimals) : t.fee != null ? 'fee ' + amount(t.fee, m.decimals) : ''}</span><small>waiting</small></span></span></a>`).join('')}</div></div>` : '';
    }, true);
    await part('dunes', 'dunes', async () => {
      const l = (await x(chain, 'explorer.dunes', { n: 12 })).items || [];
      return l.length ? all('tokens&sub=dunes', 'New dunes') + lane(l.slice(0, 12).map((d) => `<a class="tile dune" href="/_/dune/${e(chain)}/${e(d.id)}"><span class="sym">${esc(d.symbol || '¤')}</span><b>${esc(d.spaced_name || d.name || d.id)}</b>${d.mint_open ? '<span class="pill gold">mint open</span>' : ''}<small>${num(d.holders)} ${d.holders === 1 ? 'holder' : 'holders'}</small></a>`)) : '';
    });
    await part('kinds', 'ord', async () => {
      const c = await x(chain, 'explorer.inscription_types', {}), l = TYPES.filter(([k]) => k && (c.types || {})[k]).map(([k, t]) => [k, t, c.types[k]]).sort((a, b) => b[2] - a[2]);
      const ICON = { image: '🖼', svg: '✒', text: '📝', html: '🌐', json: '{ }', audio: '♪', video: '🎬', model: '🧊', other: '◇' };
      return l.length ? all('inscriptions', 'Kinds of inscription') + lane(l.map(([k, t, n]) => `<a class="tile kind" href="/?chain=${e(chain)}&tab=inscriptions&type=${k}"><span class="sym">${ICON[k] || '◇'}</span><b>${t}</b><small>${num(n)}</small></a>`), 'slow') : '';
    });
    await part('maps', 'maps', async () => {
      const r = await x(chain, 'explorer.maps', { n: 12 }), l = (r.items || []).slice(0, 12);
      return l.length ? all('maps', 'New block maps') + lane(l.map((v) => `<a class="tile map" href="/_/inscription/${e(v.id || v.number)}?chain=${e(chain)}"><span class="sym">▦</span><b>${esc(v.claim)}</b><small>#${num(v.number)}</small></a>`)) : '';
    });
    await part('colls', 'collections', async () => {
      const r = await x(chain, 'explorer.collections', { sort: 'newest', n: 12 }), l = (r.items || []).slice(0, 12);
      return l.length ? all('collections', 'Collections') + lane(l.map((c) => collCard(chain, c))) : '';
    });
    await part('feed', 'dogefeed', async () => {
      const l = ((await x(chain, 'explorer.dogefeed', { limit: 10, type: 'post' })).items || []).slice(0, 10);
      return l.length ? all('dogefeed', esc(FEEDS[chain] || 'DogeFeed')) + lane(l.map((v) => record(chain, v)), 'slow feed') : '';
    });
  }
  const collCard = (chain, c) => `<a class="ins" href="/_/collection/${e(chain)}/${e(c.kind === 'known' ? 'known:' + c.slug : c.id)}"><div class="view">${c.cover ? preview(c.cover, c.cover_ct || 'image/', c.cover_content && c.cover_content.text) : '<div class="txt">no cover</div>'}</div><div class="cap"><b>${esc(c.name)}</b><span>${num(c.count)}${c.supply != null && c.supply !== c.count ? ' of ' + num(c.supply) : ''}</span></div></a>`;

  const done = (t) => { try { const s = BigInt(t.supply); return s > 0n ? (Number(BigInt(t.minted) * 10000n / s) / 100).toFixed(2).replace(/\.?0+$/, '') + '%' : '—'; } catch (x) { return '—'; } };
  let sum = null;
  const summary = (chain) => (sum = sum || x(chain, 'explorer.summary', {}));
  const ledgerTokens = (chain, list) => (list.length ? table([['Token'], ['Id', 1], ['Supply', 1], ['Issuer']], list.map((t) => [`<a href="/_/ltoken/${e(chain)}/${e(t.id)}"><b>${esc(t.name || '(no name)')}</b></a>`, esc(t.id), t.managed ? 'managed' : esc(t.total_shown), who(chain, t.issuer, t.issuer_tag)])) : none('No arcade tokens to show.'));
  function ledgerGrid(chain, list) {
    if (!list.length) return none('No arcade inscriptions yet.');
    return `<div class="grid">${list.map((i) => {
      const c = i.content || {}, pic = /^data:image\//.test(c.data || '');
      return `<a class="ins" href="/_/app/${e(chain)}/${e(i.txid)}"><div class="view">${pic ? `<img src="${esc(c.data)}" alt="">` : `<div class="txt">${esc(c.kind === 'html' ? (String(c.text || '').match(/<title[^>]*>([^<]*)/i) || [])[1] || 'A page' : String(c.text || i.content_type || 'content').slice(0, 300))}</div>`}</div><div class="cap"><span>#${num(i.number)}</span><span>${esc(String(i.content_type || '').split(';')[0])}</span></div></a>`;
    }).join('')}</div>`;
  }

  const VERB = { comment: 'replied to', quote: 'quoted', like: 'liked', branch: 'branched', tip: 'tipped', reveal: 'revealed', delete: 'deleted', edit: 'edited', follow: 'followed' };
  /** One record of the feed. */
  function record(chain, v) {
    const a = v.account || v.author, name = v.account_handle || v.handle, t = v.target, c = v.counts;
    const pics = (Array.isArray(v.media) ? v.media : []).filter((m) => /^[0-9a-f]{64}i\d+$/.test(String(m)));
    const to = t ? (/i\d+$/.test(t) ? insLink(chain, t, short(t, 8)) : /^[0-9a-f]{64}$/.test(t) ? txLink(chain, t) : `<a href="/_/address/${e(chain)}/${e(t)}">${esc(v.target_handle ? '@' + v.target_handle : short(t, 6))}</a>`) : '';
    return `<div class="card post"><div class="h"><span><a href="/_/address/${e(chain)}/${e(a)}"><b>${esc(name ? '@' + name : short(a, 6))}</b></a> <span class="pill">${esc(v.type || 'record')}</span>${to ? ` <span class="dim">${VERB[v.type] || 'to'}</span> ${to}` : ''}</span><span class="dim">${v.ts ? when(v.ts / 1000) + ' · ' : ''}${link(`/_/block/${e(chain)}/${v.height}`, 'block ' + num(v.height))}</span></div>
      ${v.text ? `<div class="t">${esc(v.text)}</div>` : ''}${pics.map((m) => `<img loading="lazy" src="/content/${m}" alt="">`).join('')}
      <div class="dim">${c ? `♥ ${num(c.likes)} · 💬 ${num(c.comments)} · ❝ ${num(c.quotes)} · ` : ''}${v.amount ? amount(v.amount) + ' paid · ' : ''}${v.valid === false ? `not valid: ${esc(v.reason || '')}` : 'valid'}${v.deleted ? ' · deleted by its author' : ''} · ${v.inscription ? insLink(chain, v.inscription, 'inscription') : link(`/_/tx/${e(chain)}/${v.txid}`, 'transaction')}</div></div>`;
  }

  /** A tab of the home page, in `$ov`; what moves by itself is read again while it is looked at. */
  async function view(chain, tab, $ov) {
    summary(chain).then((s) => { const n = document.querySelector('.xtabs'), on = (n.innerHTML = tabs(chain, tab, s), n.querySelector('.on')); /* (In view, where the tabs are a line to push sideways.) */ if (on) n.scrollLeft = on.offsetLeft - (n.clientWidth - on.offsetWidth) / 2; }, () => { sum = null; });
    const draw = async () => { const h = await VIEWS[tab](chain); if (h !== draw.was) $ov.innerHTML = draw.was = h; };
    try { await draw(); } catch (err) { $ov.innerHTML = fail(err, (TABS.find((t) => t[0] === tab) || [])[1]); return; }
    if ((tab === 'blocks' && page() === 1) || tab === 'mempool') {
      let busy = false;
      setInterval(() => { if (document.hidden || busy || (document.activeElement && document.activeElement.matches('.pager input'))) return; busy = true; draw().catch(() => {}).finally(() => { busy = false; }); }, 30000);
    }
  }

  // ---------------------------------------------------------------- pages of one thing

  const facts = (rows) => `<div class="card"><table>${rows.filter(Boolean).map(([k, v]) => `<tr><th>${k}</th><td>${v}</td></tr>`).join('')}</table></div>`;
  const back = (chain, tab, t, more) => `<div class="sub"><a href="/?chain=${e(chain)}&tab=${tab}${more || ''}">← ${t} on ${esc(chainName(chain))}</a></div>`;

  async function collection(chain, id) {
    const size = 48, c = await x(chain, 'explorer.collection', { ...(id.startsWith('known:') ? { slug: id.slice(6) } : { id }), offset: (page() - 1) * size, n: size });
    document.title = c.name;
    $main.innerHTML = back(chain, 'collections', 'Collections') + `<h1>${esc(c.name)}</h1>` + facts([
      c.description && ['About', esc(c.description)], ['Pieces', num(c.count) + (c.supply != null ? ' of ' + num(c.supply) : '')], c.publisher && ['Published by', addrLink(chain, c.publisher)],
      c.height != null && ['Block', link(`/_/block/${e(chain)}/${c.height}`, num(c.height))], (c.traits || []).length && ['Traits', esc(c.traits.map((t) => (t && t.name) || t).join(', '))]])
      + pager(c.total, size) + ((c.items || []).length ? `<div class="grid">${c.items.map((i) => `<a class="ins" href="/_/inscription/${e(i.id)}?chain=${e(chain)}" title="${esc(Object.entries(i.traits || {}).map(([k, v]) => k + ': ' + v).join('\n'))}"><div class="view">${preview(i.id, i.ct || 'image/', i.content && i.content.text)}</div><div class="cap"><b>#${num(i.number)}</b><span>${i.n != null ? 'insc. ' + num(i.n) : ''}</span></div></a>`).join('')}</div>` : none('No pieces on this page.')) + pager(c.total, size);
  }

  async function dune(chain, id) {
    const d = await x(chain, 'explorer.dune', { id }), size = 25, sub = params.get('sub') || '', of = (v) => amount(v, d.divisibility || 0), t = d.terms;
    document.title = d.spaced_name || d.id;
    const r = await x(chain, sub ? 'explorer.dune_events' : 'explorer.dune_holders', { id: d.id, offset: (page() - 1) * size, n: size });
    const list = !r.items.length ? none('Nothing here.') : sub
      ? table([['Event'], ['Block'], ['From'], ['To'], ['Transaction'], ['Amount', 1]], r.items.map((v) => [`<span class="pill">${esc(v.kind)}</span>`, link(`/_/block/${e(chain)}/${v.height}`, num(v.height)), v.from ? addrLink(chain, v.from) : '', v.to ? addrLink(chain, v.to) : '', txLink(chain, v.txid), of(v.amount)]))
      : table([['Holder'], ['Coin'], ['Amount', 1]], r.items.map((v) => [who(chain, v.owner, v.tag), txLink(chain, v.txid), of(v.amount)]));
    $main.innerHTML = back(chain, 'tokens', 'Dunes', '&sub=dunes') + `<h1>${esc(d.spaced_name || d.id)}${d.symbol ? ' ' + esc(d.symbol) : ''} <span class="pill">${d.mint_open ? 'mint open' : t ? 'mint closed' : 'no open mint'}</span></h1>` + facts([
      ['Id', esc(d.id)], ['Number', '#' + num(d.number)], ['Supply', of(d.supply)], ['Premine', of(d.premine)], ['Minted', of(d.minted)], ['Burned', of(d.burned)], ['Mints', num(d.mints) + (t && t.cap ? ' of ' + num(t.cap) : '')],
      t && t.limit && ['Per mint', of(t.limit)], ['Etched', link(`/_/block/${e(chain)}/${d.block}`, 'block ' + num(d.block)) + (d.timestamp ? ' · ' + when(d.timestamp) : '')], ['Etching', txLink(chain, d.etching)], d.inscription && ['Inscription', insLink(chain, d.inscription, short(d.inscription, 12))]])
      + (d.mint_open && chain === 'doge' ? `<div class="mintbar"><a class="btn mintbtn" href="/_/inscribe/dunes?chain=doge&dune=${e(d.id)}">⛏ Mint ${esc(d.spaced_name || d.id)}</a><span class="dim">${t && t.cap ? `${num(Math.max(0, Number(t.cap) - Number(d.mints || 0)))} mints left · ` : ''}${t && t.limit ? of(t.limit) + ' a mint · ' : ''}you review the cost before anything is sent</span></div>` : '')
      + chips('sub', [['', `Holders · ${num(d.holders)}`], ['activity', 'Activity']], sub) + pager(r.total, size) + list + pager(r.total, size);
  }

  async function ledgerToken(chain, id) {
    const t = await x(chain, 'explorer.ledger_token', { id });
    document.title = t.name || 'Token ' + t.id;
    $main.innerHTML = back(chain, 'ledger', 'Arcade tokens', '&sub=tokens') + `<h1>${esc(t.name || 'Token ' + t.id)}</h1>` + facts([['Id', esc(t.id)], ['Supply', esc(t.total_shown) + (t.managed ? ' (managed)' : '')], ['Issuer', who(chain, t.issuer, t.issuer_tag)], t.category && ['Category', esc([t.category, t.subcategory].filter(Boolean).join(' · '))],
      t.url && ['Link', esc(t.url)], t.data && ['About', esc(t.data)], t.creation_block != null && ['Made', link(`/_/block/${e(chain)}/${t.creation_block}`, 'block ' + num(t.creation_block))], t.creation_txid && ['Transaction', txLink(chain, t.creation_txid)]])
      + '<h2>Top holders</h2>' + ((t.top || []).length ? table([['Holder'], ['Balance', 1]], t.top.map((h) => [who(chain, h.address, h.tag), esc(h.balance)])) : none('Nobody holds any.'));
  }

  return { front, tabs, known, view, collection, dune, ledgerToken };
})();
