// The Inscribe tab (web3://inscribe), after Arcade's own (dist/inscribe.js): files, names and tokens written on a chain from
// the browser's wallet. This page only asks: the browser itself builds, signs, shows the cost for approval and sends
// (inscribe.rs). What is read here comes over the mesh.
'use strict';
const INSCRIBE = (() => {
  const $ = (id) => document.getElementById(id);
  // The views at the top, and the Inscribe view's own pages, as Arcade has them.
  const VIEWS = [['', 'Start here'], ['files', 'Inscribe'], ['jobs', 'Jobs'], ['mine', 'My inscriptions'], ['feed', 'Feed']];
  const MODES = [['files', 'Files'], ['names', 'DNS names'], ['tokens', 'Tokens'], ['collection', 'Collection'], ['website', 'Website or app'], ['library', 'Library'], ['posts', 'Post']];
  const KINDS = [
    ['files', '🖼️', 'A picture or file', 'One inscription per file. Checked against the chain first: a file already there can be used, not paid for again.'],
    ['names', '🌐', 'A DNS name', 'Claim names written like a website’s, such as yourname.doge, several at once if you like. The first claim wins. (Not an @handle.)'],
    ['tokens', '◎', 'A token', 'Mint one that is open, from a list you can search, deploy your own, or make a transfer.'],
    ['website', '⌂', 'A website or app', 'A name and your site’s folder. Files already on chain and shared libraries are reused.'],
    ['collection', '▦', 'A collection', 'Many items from a few parts: one sheet of pictures, and each item is drawn from it.'],
    ['library', '⧉', 'A library', 'Code or art many people reuse: inscribed once, then used by any site. Never inscribed twice.'],
    ['posts', '✎', 'A post', 'Write on the coin’s feed, such as DogeFeed or PepeFeed. Reply, like and tip.'],
  ];
  // Dogecoin has two kinds of token: which one is asked first.
  const DOGE_TOKENS = [
    ['tokens', '◎', 'DRC-20', 'Tokens written as inscriptions. Mint one that is open from the list, deploy your own, or make a transfer.'],
    ['dunes', '◈', 'Dunes', 'Tokens written in the transaction itself, with no inscription. Mint an open one from the list, or etch your own.'],
  ];
  // Each chain's colour [accent, the ink written on it], and its own word for inscriptions (Arcade's inscribe.js).
  const TINTS = { doge: ['#ffcc00', '#111111'], pep: ['#3fbf5a', '#08200e'], peptest: ['#5fcf75', '#08200e'], ltc: ['#4f8fe6', '#ffffff'], ltctest: ['#7aa7ec', '#0b1730'], dgb: ['#2f8cff', '#ffffff'],
    dgbtest: ['#5aa4ff', '#0b1730'], flop: ['#f07a3a', '#1d0d03'], wjk: ['#e0b25a', '#1c1405'], shic: ['#f29a3d', '#1d0f02'], dogetest: ['#ffcc00', '#111111'], btc: ['#f7931a', '#1d1102'],
    btctest: ['#f7b25a', '#1d1102'], bel: ['#d4a62a', '#1a1302'], lky: ['#3cb371', '#04170b'], jkc: ['#9b8a6a', '#151109'] };
  const WORD = { doge: 'Doginals', dogetest: 'Doginals', pep: 'Pepinals', peptest: 'Pepinals', ltc: 'Ordinals', ltctest: 'Ordinals', btc: 'Ordinals', btctest: 'Ordinals', bel: 'Bellinals', lky: 'Luckinals', jkc: 'Junkinals' };
  const TEXT = 'text/plain;charset=utf-8';
  // (Every arcade asked only borrows the chain: none has read its names and tokens, so nobody can say what is free.)
  const noIndex = (e) => (/borrowed|not installed|not_installed|index is not/i.test(e.message) ? `No arcade on the mesh keeps ${C().name}'s names and tokens just now, so this can't be checked yet. Try again later, or another chain.` : '');
  const TYPES = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', webp: 'image/webp', avif: 'image/avif', svg: 'image/svg+xml', html: 'text/html;charset=utf-8', htm: 'text/html;charset=utf-8',
    js: 'text/javascript', mjs: 'text/javascript', css: 'text/css', json: 'application/json', txt: TEXT, md: 'text/markdown;charset=utf-8', mp3: 'audio/mpeg', ogg: 'audio/ogg', wav: 'audio/wav', mp4: 'video/mp4', webm: 'video/webm',
    glb: 'model/gltf-binary', gltf: 'model/gltf+json', pdf: 'application/pdf' };
  // The token kinds Arcade reads, by chain, and the endings people use for names (any other works too).
  const TOKP = { pep: 'prc-20', peptest: 'prc-20', doge: 'drc-20', dgb: 'dgb-20', wjk: 'wjk-20', shic: 'shc-20', ltc: 'ltc-20', ltctest: 'ltc-20' };
  const ENDS = {
    doge: ['doge', 'dogecoin', 'dogefeed', 'elon', 'doginals', 'dog', 'shibe', 'much', 'wow', 'such', 'very', 'kabosu', 'shib', 'inu', 'bark', 'woof', 'pup', 'puppy', 'btc', 'eth', 'sol'],
    pep: ['pepe', 'pepecoin', 'pepinals', 'frog', 'kek', 'feels', 'ribbit', 'rare', 'based', 'hop', 'lily', 'swamp', 'toad', 'smug', 'comfy'],
    dgb: ['dgb', 'digibyte', 'digi', 'byte', 'digiasset', 'digidollar', 'dgbx', 'blue', 'fast', 'secure'],
    ltc: ['ltc', 'lite', 'litecoin', 'silver', 'lit', 'charlie', 'mweb', 'scrypt'],
    flop: ['flop', 'flopcoin', 'floppy', 'disk', 'flip', 'save'],
    wjk: ['wojak', 'wjk', 'feels', 'doomer', 'bloomer', 'coomer', 'zoomer', 'npc', 'chad'],
    shic: ['shib', 'shiba', 'shibacoin', 'inu', 'shibe', 'woof', 'bark', 'pup'],
    btc: ['btc', 'bitcoin', 'sats', 'satoshi', 'hodl', 'block'],
    bel: ['bel', 'bells', 'bellscoin', 'bellinals', 'bell', 'ding'],
    lky: ['lky', 'lucky', 'luckycoin', 'clover', 'luck', 'win'],
    jkc: ['jkc', 'junk', 'junkcoin', 'scrap', 'trash', 'bin'],
  };
  const COMMON = ['ai', 'x', 'art', 'nft', 'gm', 'fun', 'lol', 'meme', 'memes', 'ord', 'ordinals', 'coin', 'cash', 'pay', 'bank', 'dao', 'web', 'app', 'game', 'games', 'play', 'club', 'vip', 'king', 'og', 'fam', 'labs', 'lab', 'io', 'xyz',
    'crypto', 'dev', 'music', 'film', 'news', 'shop', 'store', 'love', 'life', 'world', 'earth', 'space', 'moon', 'mars', 'punk', 'punks', 'ape'];
  const nameOk = (n) => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(n) && !/(map|maps|mep)$/.test(n.split('.')[1]);
  const typeOf = (f) => TYPES[f.name.includes('.') ? f.name.split('.').pop().toLowerCase() : ''] || f.type || 'application/octet-stream';
  const ends = () => [...new Set([...(ENDS[chain] || ENDS[chain.replace(/test$/, '')] || [chain.replace(/test$/, '')]), ...COMMON])];
  const size = (n) => n < 1024 ? `${n} bytes` : n < 1048576 ? `${(n / 1024).toFixed(n < 10240 ? 1 : 0)} kB` : `${(n / 1048576).toFixed(2)} MB`;
  // An amount the token index counts in its smallest units, as it is written in a mint.
  const plain = (u, dec) => {
    if (u == null || u === '') return '';
    let t;
    try { t = BigInt(u).toString(); } catch (e) { return String(u); }
    const d = Number(dec) || 0;
    if (!d) return t;
    t = t.padStart(d + 1, '0');
    const f = t.slice(-d).replace(/0+$/, '');
    return t.slice(0, -d) + (f ? '.' + f : '');
  };
  const bytesOf = (s) => new TextEncoder().encode(s).length;

  let info = { chains: [], wallet: {} }, chain = 'doge', files = [], body = null, turn = 0, jobsTimer = null;
  const tok = { op: 'mint', tick: '', max: '', lim: '', amt: '', n: '1' };
  const C = () => info.chains.find((c) => c.key === chain) || { key: chain, name: chain, unit: '', most: 400000 };

  /** Asks the browser (provider.rs): the answer, or its error thrown. */
  async function ask(what, req) {
    const r = await fetch('http://arcadewallet.localhost/' + what, { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify(Object.assign({ chain }, req)) });
    const v = await r.json();
    if (v.error) throw new Error(v.error);
    return v.result;
  }
  const say = (id, t, cls) => { const e = $(id); if (e) { e.className = cls || 'dim'; e.textContent = t; } };
  const b64 = (bytes) => new Promise((ok, no) => { const r = new FileReader(); r.onload = () => ok(String(r.result).split(',')[1] || ''); r.onerror = () => no(new Error("the file can't be read")); r.readAsDataURL(new Blob([bytes])); });

  // ---------------------------------------------------------------- the page

  async function page(which) {
    let p = which === 'dunes' || [...VIEWS, ...MODES].some((x) => x[0] === (which || '')) ? which || '' : '';
    document.title = 'Inscribe';
    dest = { text: '', r: null };
    const pre = new URLSearchParams(location.search), q = pre.get('chain');
    // From an explorer page's Mint: the token or dune filled in (once; the address keeps only the chain after).
    if (pre.get('tick') && which === 'tokens') { tok.op = 'mint'; tok.tick = pre.get('tick').slice(0, 64); tok.amt = ''; tok.n = '1'; }
    if (pre.get('dune') && which === 'dunes') { duneOp = 'mint'; preDune = pre.get('dune').slice(0, 80); }
    if (pre.get('tick') || pre.get('dune')) history.replaceState(null, '', location.pathname + (q ? '?chain=' + encodeURIComponent(q) : ''));
    try { chain = q || sessionStorage.getItem('chain') || 'doge'; } catch (e) { chain = q || 'doge'; }
    info = await ask('_ins_info', {});
    if (!info.chains.some((c) => c.key === chain)) { chain = 'doge'; info = await ask('_ins_info', {}); }
    // (Dunes are Dogecoin's alone.)
    if (p === 'dunes' && chain !== 'doge') p = 'tokens';
    const on = p === 'dunes' ? 'tokens' : p, mode = MODES.some((x) => x[0] === on), t = TINTS[chain];
    const opt = (test) => info.chains.filter((c) => c.test === test).map((c) => `<option value="${esc(c.key)}" ${c.key === chain ? 'selected' : ''}><img src="${coinPic(c.key)}" alt="">${esc(c.name)}</option>`).join('');
    const main = document.getElementById('main');
    main.innerHTML = `<div class="insc"><div class="ihero"><div class="l"><span class="word">${esc(C().name)} · ${WORD[chain] || 'Inscriptions'}</span><h1>Inscribe</h1>
        <p>Put files, names, tokens and websites on chain for good, from this browser's wallet. You see the full cost before anything is signed.</p>
        <select class="in pics" id="i_chain" aria-label="Chain"><button><selectedcontent></selectedcontent></button><optgroup label="Chains">${opt(false)}</optgroup><optgroup label="Testnets">${opt(true)}</optgroup></select></div><div class="r" id="i_have"></div></div>
      <div class="tabs views">${VIEWS.map(([k, n]) => `<button data-page="${k}" class="${k === p || (k === 'files' && mode) ? 'on' : ''}">${n}</button>`).join('')}</div>
      ${mode ? `<div class="modes">${MODES.map(([k, n]) => `<button data-page="${k}" class="${k === on ? 'on' : ''}">${k === 'tokens' && chain !== 'doge' && TOKP[chain] ? TOKP[chain].toUpperCase() : n}</button>`).join('')}</div>` : ''}${on === 'tokens' && chain === 'doge' ? `<div class="subs">${DOGE_TOKENS.map(([k, , n]) => `<button data-page="${k}" class="${k === p ? 'on' : ''}">${n}</button>`).join('')}</div>` : ''}<div id="i_body"></div></div>`;
    if (t) { main.firstChild.style.setProperty('--ic', t[0]); main.firstChild.style.setProperty('--ic-ink', t[1]); }
    body = $('i_body');
    $('i_chain').onchange = (e) => { chain = e.target.value; dest = { text: '', r: null }; tok.tick = tok.amt = ''; try { sessionStorage.setItem('chain', chain); } catch (x) {} history.replaceState(null, '', location.pathname); page(p); };
    links(main);
    window.onpopstate = () => page(location.pathname.split('/')[3] || '');
    clearInterval(jobsTimer);
    turn += 1;
    have();
    const w = info.wallet.exists ? '' : '<div class="notice">You need a wallet to inscribe: press <b>Make a wallet</b> at the top right.</div>';
    if (p === 'files') return filesPage(w);
    if (p === 'names') return names(w);
    if (p === 'tokens') return tokens(w);
    if (p === 'dunes') return dunes(w);
    if (p === 'website') return makers.site('site');
    if (p === 'library') return makers.site('library');
    if (p === 'collection') return makers.collection();
    if (p === 'posts' || p === 'feed') return makers.posts();
    if (p === 'jobs') return jobs();
    if (p === 'mine') return mine();
    return start(w);
  }
  const links = (box) => box.querySelectorAll('[data-page]').forEach((b) => { b.onclick = () => { history.pushState(null, '', '/_/inscribe' + (b.dataset.page ? '/' + b.dataset.page : '')); page(b.dataset.page); }; });

  /** The right of the top box: what the wallet can spend on this chain, and its address. */
  const had = {};
  let haveT = null;
  async function have() {
    clearTimeout(haveT);
    const on = chain, box = $('i_have'), a = info.wallet.address;
    const put = (amount, more) => { box.innerHTML = `<div class="stat1"><span>Available</span><b>${amount}</b></div>${more || ''}<code title="This wallet's ${esc(C().name)} address">${esc(a)}</code>`; };
    if (!a) {
      box.innerHTML = `<div class="stat1"><span>Wallet</span><b>${info.wallet.exists ? 'Locked' : 'None yet'}</b></div><button class="btn" id="i_unlock">${info.wallet.exists ? 'Open the wallet' : 'Make a wallet'}</button>`;
      $('i_unlock').onclick = () => askBrowser('wallet');
      const look = async () => {
        if (!box.isConnected) return;
        try { const i = await ask('_ins_info', {}); if (i.wallet.address && box.isConnected && chain === on) { info = i; return have(); } } catch (e) {}
        haveT = setTimeout(look, 2500);
      };
      haveT = setTimeout(look, 2500);
      return;
    }
    const k = on + a, unit = esc(C().unit), text = (h) => `${esc(h.free)} ${unit}`, wait = (h) => (h.waiting ? `<div class="dim">${esc(h.waiting)} ${unit} more is waiting for a block</div>` : '');
    if (had[k]) put(text(had[k]), wait(had[k])); else put('<span class="dim">…</span>');
    if (had[k] && Date.now() - had[k].at < 30000) return;
    try {
      const h = await ask('_ins_have', { chain: on });
      had[k] = Object.assign(h, { at: Date.now() });
      if (box.isConnected && chain === on) put(text(h), wait(h));
    } catch (e) { if (box.isConnected && chain === on && !had[k]) put('not known', `<div class="dim">${esc(e.message)}</div>`); }
  }

  // ---------------------------------------------------------------- start here

  const panes = (list) => list.map(([k, i, n, d]) => `<button class="kind" data-page="${k}"><span class="i" aria-hidden="true">${i}</span><b>${n}</b><span class="dim">${d}</span></button>`).join('');
  async function start(w) {
    body.innerHTML = `${w}<div id="i_going"></div><div class="card"><div class="cap1">What do you want to put on chain?</div><p class="dim">Every file is looked up first: what is on ${esc(C().name)} already can be used as it is, so you don't pay for it twice.</p>
      <div class="kinds">${panes(KINDS)}</div></div>`;
    links(body);
    if (chain === 'doge') body.querySelector('[data-page="tokens"]').onclick = () => {
      body.querySelector('.card').innerHTML = `<div class="cap1">Which kind of token?</div><p class="dim">Dogecoin has two. They are separate: a DRC-20 token and a dune can have the same name.</p><div class="kinds">${panes(DOGE_TOKENS)}</div><div class="row" style="margin-top:14px"><button class="btn ghost" data-page="">← Back</button></div>`;
      links(body);
      body.querySelector('.kind').focus();
    };
    try {
      const r = await ask('_ins_jobs', {}), going = r.jobs.filter((j) => j.state === 'sending' || j.state === 'refused');
      if (!going.length || !$('i_going')) return;
      $('i_going').innerHTML = `<div class="notice">${going.length === 1 ? `Not finished: <b>${esc(going[0].title)}</b>.` : `${going.length} jobs aren't finished.`} <button class="btn ghost" data-page="jobs">See Jobs</button></div>`;
      links($('i_going'));
    } catch (e) {}
  }

  // Who gets it: an @name, a name on the chain (milk.doge) or an address; empty is the user's own wallet. A name is looked up
  // in the chain's index while it's typed (payto.rs); leaving the box puts the address found in it, to be checked.
  let dest = { text: '', r: null }, whoT = null;
  const isName = (q) => /^@.|.\../.test(q) || /^[a-z0-9][a-z0-9-]{1,23}$/i.test(q);
  const toField = (label) => `<label class="f">${label || 'Send to another wallet (empty: your own)'}<input class="in" id="i_to" value="${esc(dest.text)}" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="@name, name.${esc(ends()[0])} or an address"></label><div id="i_who" class="iwho" role="status">${whoHtml()}</div>`;
  function whoHtml() {
    const r = dest.r;
    if (dest.err) return `<span class="bad">${esc(dest.err)}</span>`;
    if (dest.wait) return '<span class="dim">Looking it up on the mesh…</span>';
    if (!r || (!r.name && !r.options)) return '';
    if (r.options) return `More than one wallet has that name on ${esc(C().name)}. Pick one:${r.options.map((o, i) => `<button class="whopick" data-who="${i}"><b>${esc(o.name)}</b>${o.own ? ' (your own wallet)' : ''}<span class="mono">${esc(o.address)}</span></button>`).join('')}`;
    return `⚠ <b>${esc(r.name)}</b> is ${r.own ? 'your own wallet' : 'at this address'} on ${esc(C().name)}. ${r.note ? esc(r.note) + ' ' : ''}Make sure it is the right wallet before you inscribe:<span class="mono">${esc(r.address)}</span>`;
  }
  const drawWho = () => { if ($('i_who')) $('i_who').innerHTML = whoHtml(); };
  function fillTo() {
    const f = $('i_to'), r = dest.r;
    if (f && r && r.name && f.value !== r.address) f.value = dest.text = r.address;
  }
  async function findWho() {
    const me = dest, q = me.text.trim();
    me.wait = true;
    me.err = '';
    drawWho();
    try { me.r = await ask('_ins_who', { to: q }); } catch (e) { me.err = e.message; }
    me.wait = false;
    if (me !== dest) return;
    drawWho();
    if (document.activeElement !== $('i_to')) fillTo();
  }
  document.addEventListener('input', (e) => {
    if (e.target.id !== 'i_to') return;
    dest = { text: e.target.value, r: null };
    clearTimeout(whoT);
    drawWho();
    if (isName(dest.text.trim())) whoT = setTimeout(findWho, 600);
  });
  document.addEventListener('focusout', (e) => { if (e.target.id === 'i_to') fillTo(); });
  document.addEventListener('click', (e) => {
    const b = e.target.closest && e.target.closest('[data-who]');
    if (!b || !dest.r || !dest.r.options) return;
    dest.r = dest.r.options[+b.dataset.who];
    fillTo();
    drawWho();
  });
  /** {to, to_name} for what is in the box. */
  async function payee() {
    if (!$('i_to') || $('i_to').closest('[hidden]') || !dest.text.trim()) return { to: '' };
    clearTimeout(whoT);
    if (!dest.r) await findWho();
    if (dest.err) throw new Error(dest.err);
    if (!dest.r || dest.r.options) throw new Error('More than one wallet has that name: pick one first.');
    fillTo();
    return { to: dest.r.address, to_name: dest.r.name || '' };
  }
  const foot = (b) => `<div id="i_cost"></div><div class="row"><button class="btn" id="i_go" disabled>${b}</button><span id="i_msg" role="status"></span></div>`;

  /** The cost of `items`, shown as they change. */
  let costT = null;
  function cost(items, quote) {
    const go = $('i_go'), my = ++turn;
    go.disabled = true;
    clearTimeout(costT);
    $('i_cost').innerHTML = items.length ? '<div class="dim">Working out the cost…</div>' : '';
    if (!items.length) return;
    costT = setTimeout(async () => {
      try {
        const q = quote ? await quote() : await ask('_ins_quote', { items: await sendable(items) });
        if (my !== turn || !$('i_cost')) return;
        $('i_cost').innerHTML = `<div class="card"><div class="row" style="justify-content:space-between"><b>About ${esc(q.total)} ${esc(q.unit)}</b><span class="dim">${q.transactions} transaction${q.transactions === 1 ? '' : 's'} · ${q.rounds > 1 ? `at least ${q.rounds} blocks` : 'sent in one go'}</span></div>
          <div class="dim">${esc(q.fee)} ${esc(q.unit)} in network fees, and ${esc(q.postage)} ${esc(q.unit)} that stays with ${quote ? 'the dunes' : items.length === 1 ? 'the inscription' : 'the inscriptions'}.${q.supply ? ` Supply in all: ${esc(many(q.supply))}.` : ''} You approve the exact amount before anything is sent.</div>
          ${q.rounds > 1 ? '<div class="dim">Keep the browser running until it has all gone out: minimised is fine, or turn on Run in background. If it closes, it carries on when you open it again.</div>' : ''}</div>`;
        go.disabled = !info.wallet.exists;
      } catch (e) { if (my === turn && $('i_cost')) $('i_cost').innerHTML = `<div class="error">${esc(e.message)}</div>`; }
    }, 350);
  }
  const sendable = (items) => Promise.all(items.map(async (i) => i.bytes ? { name: i.name, type: i.type, kind: i.kind, b64: i.b64 || (i.b64 = await b64(i.bytes)) } : i));

  /** Hands `items` over: the browser asks the user, signs, keeps and sends. */
  async function send(items, again, title, dune) {
    const go = $('i_go');
    go.disabled = true;
    say('i_msg', 'Checking your coins with the mesh, then asking you to approve at the right…');
    try {
      const who = await payee();
      if (dune) await ask('_ins_dune_go', Object.assign(who, dune));
      else await ask('_ins_go', Object.assign(who, { items: await sendable(items), title, again: !!again }));
      files = [];
      dest = { text: '', r: null };
      history.pushState(null, '', '/_/inscribe/jobs');
      return page('jobs');
    } catch (e) {
      go.disabled = false;
      say('i_msg', e.message === 'the user said no' ? 'Not approved: nothing was sent.' : e.message, 'bad');
    }
  }

  // ---------------------------------------------------------------- files

  function filesPage(w) {
    body.innerHTML = `${w}<div class="ibox card"><div class="drop" id="i_drop" tabindex="0" role="button">Drop files here, or click to pick them<br><small>Up to ${size(C().most)} a file on ${esc(C().name)}. Pictures, pages, text, sound, 3D…</small></div><input type="file" id="i_pick" multiple hidden>
      <div id="i_files"></div>${toField()}${foot('Inscribe')}</div>`;
    const drop = $('i_drop'), pick = $('i_pick');
    drop.onclick = () => pick.click();
    drop.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick.click(); } };
    drop.ondragover = (e) => { e.preventDefault(); drop.classList.add('over'); };
    drop.ondragleave = () => drop.classList.remove('over');
    drop.ondrop = (e) => { e.preventDefault(); drop.classList.remove('over'); add(e.dataTransfer.files); };
    pick.onchange = () => { add(pick.files); pick.value = ''; };
    $('i_go').onclick = () => {
      const g = numberGaps();
      if (g && !g.ok) return say('i_msg', g.why, 'bad');
      send(ordered().filter(fits));
    };
    drawFiles();
  }
  const fits = (f) => f.bytes.length > 0 && f.bytes.length <= C().most;
  const anyNum = (name) => { const m = String(name).match(/\d+/); return m ? Number(m[0]) : null; };
  // A five-digit number at the start or the end of a name (its ending aside): 00001-box.png, character-crate-00040.html.
  const five = (name) => {
    const b = String(name).replace(/\.[^.]*$/, '');
    const m = b.match(/^(\d{5})(?!\d)/) || b.match(/(?<!\d)(\d{5})$/);
    return m ? Number(m[1]) : null;
  };
  const pad5 = (n) => String(n).padStart(5, '0');
  /** Files with a five-digit number always first, lowest first (as added, for the same number); the others after them in the list's order. */
  function ordered() {
    const n = files.map((f, i) => [f, i]).filter(([f]) => five(f.name) !== null).sort((a, b) => five(a[0].name) - five(b[0].name) || a[1] - b[1]).map(([f]) => f);
    return n.concat(files.filter((f) => five(f.name) === null));
  }
  /** A number missing between the lowest and the highest, or one used twice, stops numbered files going out. */
  function numberGaps() {
    const ns = files.map((f) => five(f.name)).filter((n) => n !== null).sort((a, b) => a - b);
    if (!ns.length) return null;
    const twice = [...new Set(ns.filter((n, i) => i && ns[i - 1] === n))];
    const missing = [];
    for (let i = 1; i < ns.length && missing.length < 21; i++) for (let n = ns[i - 1] + 1; n < ns[i] && missing.length < 21; n++) missing.push(n);
    const range = `${pad5(ns[0])} to ${pad5(ns[ns.length - 1])}`;
    if (!twice.length && !missing.length) return { ok: true, range };
    const parts = [];
    if (missing.length) parts.push(`missing ${missing.slice(0, 20).map(pad5).join(', ')}${missing.length > 20 ? '…' : ''}`);
    if (twice.length) parts.push(`more than one file numbered ${twice.slice(0, 20).map(pad5).join(', ')}`);
    return { ok: false, range, why: `The numbered files go out in order, ${range}, with none skipped: ${parts.join('; ')}. Add or remove files so every number is there once.` };
  }

  // A job takes up to MOST_FILES files (inscribe.rs ITEMS). Past BIG, the page doesn't ask the mesh whether each one is on
  // the chain already (that would be one question per file), and lists only the first SHOWN of them.
  const MOST_FILES = 10000, BIG = 200, SHOWN = 100;
  async function add(list) {
    const picked = [...list]; // (a copy: the picker empties its own list)
    const big = files.length + picked.length > BIG;
    // (A batch whose names all have a number comes in in number order: 1, 2, 10.)
    if (picked.length > 1 && picked.every((f) => anyNum(f.name) !== null)) picked.sort((a, b) => anyNum(a.name) - anyNum(b.name));
    let n = 0;
    for (const f of picked) {
      if (files.length >= MOST_FILES) { say('i_msg', `At most ${MOST_FILES.toLocaleString()} files at a time.`, 'bad'); break; }
      if (big && ++n % 250 === 0) say('i_msg', `Reading the files: ${n.toLocaleString()} of ${picked.length.toLocaleString()}…`);
      if (f.size > 5000000) { say('i_msg', `${f.name} is ${size(f.size)}: too big to inscribe.`, 'bad'); continue; }
      const bytes = new Uint8Array(await f.arrayBuffer());
      const it = { name: f.name, type: typeOf(f), kind: 'file', bytes, pic: /^image\//.test(f.type) ? URL.createObjectURL(f) : null };
      files.push(it);
      if (bytes.length && !big) look(it);
    }
    if (big) say('i_msg', `${files.length.toLocaleString()} files. With this many, they aren't checked against the chain one by one first.`);
    drawFiles();
  }
  /** Whether exactly these bytes are on the chain already. */
  async function look(f) {
    const on = chain;
    try {
      const sha = [...new Uint8Array(await crypto.subtle.digest('SHA-256', f.bytes))].map((b) => b.toString(16).padStart(2, '0')).join('');
      const r = await x(on, 'explorer.find_sha', { sha256: sha });
      f.there = r && r.found ? { chain: on, id: r.id } : { chain: on };
    } catch (e) { f.there = { chain: on }; }
    if ($('i_files')) drawFiles(true);
  }
  function drawFiles(same) {
    const box = $('i_files');
    files = ordered();
    const g = numberGaps(), free = files.filter((f) => five(f.name) === null);
    const mv = (f, i) => five(f.name) !== null || free.length < 2 ? '' : `<button class="btn ghost" data-up="${i}" title="Move up"${free[0] === f ? ' disabled' : ''}>↑</button><button class="btn ghost" data-down="${i}" title="Move down"${free[free.length - 1] === f ? ' disabled' : ''}>↓</button>`;
    box.innerHTML = (g ? `<div class="${g.ok ? 'dim' : 'bad'}" style="margin:8px 0">${esc(g.ok ? `Numbered files go out in number order, ${g.range}; the rest after them, in the order shown (↑ ↓ to move them).` : g.why)}</div>` : '') + files.slice(0, SHOWN).map((f, i) => `<div class="ifile"><div class="pic">${f.pic ? `<img src="${f.pic}" alt="">` : esc((f.name.split('.').pop() || '?').slice(0, 5))}</div><div class="g"><b>${esc(f.name)}</b><br><span class="dim">${size(f.bytes.length)} · ${esc(f.type)}${five(f.name) !== null ? ` · number ${pad5(five(f.name))}` : ''}</span>
      ${!fits(f) ? `<br><span class="bad">${f.bytes.length ? `Too big for ${esc(C().name)}: at most ${size(C().most)}` : 'Empty'}. It is left out.</span>` : ''}
      ${f.there && f.there.chain === chain && f.there.id ? `<br><span class="good">Already on ${esc(C().name)}: <a href="/_/inscription/${esc(f.there.id)}?chain=${esc(chain)}">see it</a>. You can use that one for free.</span>` : ''}</div>${mv(f, i)}<button class="btn ghost" data-off="${i}">Remove</button></div>`).join('')
      + (files.length > SHOWN ? `<div class="dim" style="margin:8px 0">…and ${(files.length - SHOWN).toLocaleString()} more (${files.length.toLocaleString()} files in all, ${size(files.reduce((t, f) => t + f.bytes.length, 0))}). All of them go in the job, in this order; <b>Download ids</b> on the Jobs page gives every file's id when it's done.</div>` : '');
    const swap = (i, d) => {
      const a = free.indexOf(files[i]), b = a + d;
      if (a < 0 || b < 0 || b >= free.length) return;
      [free[a], free[b]] = [free[b], free[a]];
      files = files.filter((f) => five(f.name) !== null).concat(free);
      drawFiles();
    };
    box.querySelectorAll('[data-up]').forEach((b) => { b.onclick = () => swap(+b.dataset.up, -1); });
    box.querySelectorAll('[data-down]').forEach((b) => { b.onclick = () => swap(+b.dataset.down, 1); });
    box.querySelectorAll('[data-off]').forEach((b) => { b.onclick = () => { const f = files.splice(+b.dataset.off, 1)[0]; if (f.pic) URL.revokeObjectURL(f.pic); drawFiles(); }; });
    if (!same) cost(files.filter(fits));
    if (g && !g.ok) { clearTimeout(costT); turn++; $('i_go').disabled = true; $('i_cost').innerHTML = ''; }
  }

  // ---------------------------------------------------------------- names

  // Who has a name, {claim, holder, site} (claim null: nobody). Asked as the wallet asks it: "explorer.name" answers a free
  // name with an error, and the arcade then goes round the mesh with it before it says so. Kept a minute, so the lines
  // checked already aren't asked again at each key.
  const whoHas = new Map();
  async function nameOf(on, n) {
    const k = on + '|' + n, had = whoHas.get(k);
    if (had && Date.now() - had.at < 60000) return had.v;
    const v = await x(on, 'explorer.site', { name: n });
    if (!v.claim && v.name !== n) throw new Error("that name can't be read");
    whoHas.set(k, { at: Date.now(), v });
    return v;
  }

  function names(w) {
    body.innerHTML = `${w}<div class="ibox card"><div class="cap1">DNS names on ${esc(C().name)}</div><p class="dim">These are written like a website’s name and live on this chain; they aren’t @handles. Type the name you want: anything.ending, one dot, one name a line. The first claim wins, so each is checked as you type and again just before it is sent. Click an ending to use it.</p>
      <textarea class="in" id="i_names" spellcheck="false" placeholder="yourname.${esc(ends()[0])}"></textarea><div class="chips">${ends().map((e) => `<button data-end="${esc(e)}">.${esc(e)}</button>`).join('')}</div><div id="i_state"></div>${toField()}${foot('Inscribe')}</div>`;
    const box = $('i_names');
    let items = [], t = null;
    const check = async () => {
      const my = ++turn, on = chain;
      items = [];
      cost([]);
      const list = [...new Set(box.value.toLowerCase().split(/[\s,]+/).filter(Boolean))].slice(0, 100);
      const now = turn;
      const st = {};
      const draw = () => { $('i_state').innerHTML = list.map((n) => `<div>${st[n] || `<span class="dim">Checking ${esc(n)}…</span>`}</div>`).join(''); };
      draw();
      await Promise.all(list.map(async (n) => {
        if (!nameOk(n)) { st[n] = `<span class="bad">${esc(n)} isn't a name: one dot, letters, digits and inner hyphens.</span>`; return; }
        try {
          const h = await nameOf(on, n);
          st[n] = h.claim ? `<span class="bad">${esc(n)} is taken${h.holder && h.holder === info.wallet.address ? ': you hold it' : ''}.</span>` : '';
        } catch (e) { st[n] = `<span class="bad">${esc(noIndex(e) || `Couldn't check ${n}: ${e.message}`)}</span>`; }
        if (!st[n]) { st[n] = `<span class="good">${esc(n)} is free on ${esc(C().name)}.</span>`; items.push({ name: n, type: TEXT, kind: 'name', text: n }); }
        if (turn === now && $('i_state')) draw();
      }));
      if (turn !== now || !$('i_state') || my > now) return;
      draw();
      cost(items);
    };
    box.oninput = () => { clearTimeout(t); $('i_go').disabled = true; t = setTimeout(check, 500); };
    body.querySelectorAll('[data-end]').forEach((b) => { b.onclick = () => {
      // (The line being typed on.)
      const l = box.value.split('\n'), i = box.value.slice(0, box.selectionStart).split('\n').length - 1;
      l[i] = (l[i].trim().split('.')[0] || 'yourname') + '.' + b.dataset.end;
      box.value = l.join('\n');
      box.focus();
      const end = l.slice(0, i + 1).join('\n').length;
      box.setSelectionRange(end, end);
      check();
    }; });
    $('i_go').onclick = () => send(items);
  }

  // ---------------------------------------------------------------- tokens

  function tokens(w) {
    const p = TOKP[chain];
    if (!p) { body.innerHTML = `<div class="notice">${esc(C().name)} has no token format arcades read. Pick another chain above.</div>`; return; }
    const num = (s) => /^[0-9]+(\.[0-9]+)?$/.test(s) && Number(s) > 0;
    const f = (id, label, ph) => `<label class="f">${label}<input class="in" id="t_${id}" value="${esc(tok[id])}" placeholder="${ph}" autocomplete="off" spellcheck="false"></label>`;
    const mint = tok.op === 'mint';
    body.innerHTML = `${w}<div class="subs">${[['deploy', 'Deploy'], ['mint', 'Mint'], ['transfer', 'Transfer']].map(([k, n]) => `<button data-op="${k}" class="${tok.op === k ? 'on' : ''}">${n}</button>`).join('')}</div>
      <div class="ibox card" id="t_form" ${mint && !tok.tick ? 'hidden' : ''}><div class="cap1">${mint ? 'Mint <span id="t_what"></span>' : tok.op === 'deploy' ? `Deploy a ${p.toUpperCase()} token` : `Transfer a ${p.toUpperCase()} token`}</div>
      <p class="dim">${tok.op === 'transfer' ? 'To send tokens, open them in your wallet (Wallet › Tokens › Send): that does both steps for you. This makes only the transfer note, in your own wallet; then you send that inscription to whoever gets the tokens.' : tok.op === 'deploy' ? 'The first to deploy a ticker has it.' : 'Each mint is its own inscription. One that lands after the supply has run out gives nothing.'}</p>
      <div class="row">${f('tick', 'Ticker', 'frog')}${tok.op === 'deploy' ? f('max', 'Most there will be', '21000000') + f('lim', 'Most one mint gives', '1000') : f('amt', 'Amount', '1000')}${tok.op === 'mint' ? f('n', 'How many mints', '1') : ''}</div>
      <div id="i_state"></div>${mint ? toField('Mint to another wallet (empty: your own)') : tok.op === 'deploy' ? toField() : ''}${foot(mint ? 'Mint' : 'Inscribe')}</div>${mint ? `<div class="ibox card"><div class="cap1">Open to mint on ${esc(C().name)}</div><input class="in" type="search" id="t_find" placeholder="Search a ticker" autocomplete="off" spellcheck="false">
      ${p === 'drc-20' ? `<div class="chips" id="t_lens"><span class="dim">Ticker length:</span>${[0, 1, 2, 3, 4, 5, 6].map((n) => `<button data-len="${n}" title="${n ? `${n}-byte tickers` : 'Every length'}">${n || 'All'}</button>`).join('')}</div>` : ''}
      <div id="t_list"></div><div class="row" id="t_pager"></div></div>` : ''}`;
    // As the index reads it: 4 bytes, but 1 to 16 characters on WJK-20 and 1 to 6 bytes on Dogecoin's DRC-20.
    const tickBad = (v) => {
      if (p === 'wjk-20') return [...v].length >= 1 && [...v].length <= 16 ? '' : 'A ticker here is 1 to 16 characters.';
      const n = bytesOf(v);
      if (p === 'drc-20') return v.includes('|') ? 'A ticker can\'t have "|" in it.' : n >= 1 && n <= 6 ? '' : 'A ticker here is 1 to 6 characters (an emoji counts as 2 to 4).';
      return n === 4 ? '' : 'A ticker here is exactly 4 characters.';
    };
    let items = [], t = null;
    const check = async () => {
      const on = chain;
      items = [];
      cost([]);
      const now = turn, v = tok.tick.trim(), state = (s, c) => { $('i_state').innerHTML = s ? `<span class="${c}">${esc(s)}</span>` : ''; };
      if (!v) return state('');
      if (tickBad(v)) return state(tickBad(v), 'bad');
      state(`Checking ${v}…`, 'dim');
      let i = null;
      try { i = await x(on, 'explorer.token', { tick: v.toLowerCase() }); } catch (e) { if (!/no token/i.test(e.message)) { if (turn === now) state(noIndex(e) || `Couldn't check ${v}: ${e.message}`, 'bad'); return; } }
      if (turn !== now || !$('i_state')) return;
      if (i && i.token) i = i.token;
      const there = i && (i.tick || i.max || i.deploy);
      if (tok.op === 'deploy') {
        if (there) return state(`${v} is taken: try another ticker.`, 'bad');
        state(`${v} is free on ${C().name}.`, 'good');
        if (!num(tok.max) || (tok.lim && !num(tok.lim))) return;
      } else {
        if (!there) return state(`${v} isn't deployed on ${C().name}.`, 'bad');
        const lim = plain(i.lim, i.dec), name = i.shown || i.tick || v;
        let gone = false;
        try { gone = i.minted != null && i.supply != null && BigInt(i.minted) >= BigInt(i.supply); } catch (e) {}
        if (tok.op === 'mint' && gone) return state(`${name} is fully minted: another mint would give nothing.`, 'bad');
        let left = null;
        try { left = (BigInt(i.supply) - BigInt(i.minted)) / BigInt(i.lim); } catch (e) {}
        if (mint) $('t_what').textContent = seen(name);
        state(`${seen(name)} is deployed${lim ? `: at most ${lim} a mint` : ''}${mint && left != null ? `, ${left.toLocaleString()} mints left` : ''}.`, 'good');
        if (mint && left != null && BigInt(Math.max(1, Math.floor(Number(tok.n)) || 1)) > left) return state(`Only ${left.toLocaleString()} mints of ${seen(name)} are left.`, 'bad');
        if (tok.op === 'mint' && lim && !tok.amt) { tok.amt = lim; $('t_amt').value = lim; }
        if (!num(tok.amt)) return;
        if (tok.op === 'mint' && lim && Number(tok.amt) > Number(lim)) return state(`One mint of ${name} gives at most ${lim}.`, 'bad');
      }
      const b = { p, op: tok.op, tick: v };
      if (tok.op === 'deploy') { b.max = tok.max; if (tok.lim) b.lim = tok.lim; } else b.amt = tok.amt;
      const n = tok.op === 'mint' ? Math.min(100, Math.max(1, Math.floor(Number(tok.n)) || 1)) : 1;
      items = Array.from({ length: n }, () => ({ name: `${p} ${tok.op} ${v}`, type: TEXT, kind: tok.op === 'deploy' ? 'deploy' : 'token', text: JSON.stringify(b) }));
      cost(items);
    };
    for (const k of ['tick', 'max', 'lim', 'amt', 'n']) { const e = $('t_' + k); if (e) e.oninput = () => { tok[k] = e.value.trim(); $('i_go').disabled = true; clearTimeout(t); t = setTimeout(check, 500); }; }
    body.querySelectorAll('[data-op]').forEach((b) => { b.onclick = () => { if (tok.op !== b.dataset.op) tok.tick = tok.amt = ''; tok.op = b.dataset.op; tokens(w); }; });
    $('i_go').onclick = () => send(items, tok.op === 'mint');
    if (tok.tick) check();
    if (mint) openTokens((v, lim) => {
      tok.tick = v;
      tok.amt = lim;
      $('t_form').hidden = false;
      $('t_what').textContent = seen(v);
      $('t_tick').value = v;
      $('t_amt').value = lim;
      $('t_form').scrollIntoView({ block: 'nearest', behavior: 'smooth' });
      check();
    });
  }

  // (A space in a ticker shows as a mark.)
  const seen = (t) => String(t).replace(/ /g, '␣');
  /** Thousands marked, however many digits. */
  const many = (s) => { const [a, b] = String(s).split('.'); return a.replace(/\B(?=(\d{3})+$)/g, ',') + (b ? '.' + b : ''); };

  /** The tokens still open to mint on this chain: searched by ticker, and on Dogecoin by its length. */
  function openTokens(choose) {
    const on = chain, lens = !!$('t_lens');
    listOf({
      read: async (q, len, at) => {
        const r = await x(on, 'explorer.tokens', { open: true, q: q || undefined, bytes: len || undefined, offset: at * 50, n: 50 });
        return Object.assign({}, r, { full: (r.items || []).length === 50, items: (r.items || []).filter((k) => !len || bytesOf(k.shown || k.tick) === len) });
      },
      none: (q, len) => (q ? 'No open token matches that ticker.' : len ? `No ${len}-byte token is open to mint.` : 'No token is open to mint.'),
      row: (k) => {
        let left = 0n, pct = 0;
        try { const sup = BigInt(k.supply), got = BigInt(k.minted || 0), lim = BigInt(k.lim || 0); left = lim > 0n ? (sup - got) / lim : 0n; pct = Number(got * 1000n / (sup || 1n)) / 10; } catch (e) {}
        const v = k.shown || k.tick, n = bytesOf(v);
        return [seen(v), `${lens ? `${n} byte${n === 1 ? '' : 's'} · ` : ''}${many(plain(k.lim, k.dec))} a mint · ${left.toLocaleString()} mint${left === 1n ? '' : 's'} left · ${pct}% minted`, pct];
      },
      choose: (k) => choose(k.shown || k.tick, plain(k.lim, k.dec)),
    });
  }

  /** A list to pick from, 50 at a time, with its search and, when there are any, its length buttons. */
  function listOf({ read, none, row, choose, foot }) {
    const find = $('t_find'), list = $('t_list'), pager = $('t_pager'), lens = $('t_lens');
    let at = 0, len = 0, my = 0, t = null;
    const load = async () => {
      const me = ++my, q = find.value.trim();
      if (lens) lens.querySelectorAll('button').forEach((b) => b.classList.toggle('on', +b.dataset.len === len));
      list.innerHTML = '<div class="dim">Reading from the mesh…</div>';
      pager.innerHTML = '';
      let r;
      try { r = await read(q, len, at); } catch (e) { if (me === my && list.isConnected) list.innerHTML = fail(e, 'The list'); return; }
      if (me !== my || !list.isConnected) return;
      const its = r.items || [];
      list.innerHTML = its.map((k, i) => {
        const [name, say, pct] = row(k);
        return `<button class="tokrow" data-i="${i}"><b>${esc(name)}</b><span class="dim">${esc(say)}</span><span class="meter"><i style="width:${Math.min(100, Math.max(1, pct))}%"></i></span></button>`;
      }).join('') || `<div class="dim">${esc(none(q, len))}</div>`;
      list.querySelectorAll('[data-i]').forEach((b) => { b.onclick = () => choose(its[+b.dataset.i]); });
      pager.innerHTML = `${at ? '<button class="btn ghost" data-go="-1">← Previous</button>' : ''}<span class="dim">Page ${at + 1}${foot ? esc(foot(r)) : ''}</span>${r.full || its.length === 50 ? '<button class="btn ghost" data-go="1">Next →</button>' : ''}`;
      pager.querySelectorAll('[data-go]').forEach((b) => { b.onclick = () => { at += +b.dataset.go; load(); }; });
    };
    find.oninput = () => { clearTimeout(t); t = setTimeout(() => { at = 0; load(); }, 350); };
    if (lens) lens.querySelectorAll('button').forEach((b) => { b.onclick = () => { len = +b.dataset.len; at = 0; load(); }; });
    load();
  }

  // ---------------------------------------------------------------- dunes (Dogecoin)

  const DUNE = () => ({ name: '', symbol: '', divisibility: '8', premine: '', open: true, amount: '', cap: '', height_start: '', height_end: '', offset_start: '', offset_end: '' });
  const EMOJI = ['🐕', '🐶', '🦴', '🚀', '🌕', '💎', '🔥', '🪙', '💰', '👑', '⚡', '🌈', '🍀', '🎮', '🏜️', '🌵', '☀️', '🐸', '🦊', '🐱', '🦁', '🐉', '👽', '🤖', '🍕', '🍩', '⭐', '❤️', '🎯', '🧿'];
  let duneOp = 'mint', dune = DUNE(), preDune = '';
  function dunes(w) {
    body.innerHTML = `${w}<div class="subs">${[['etch', 'Etch'], ['mint', 'Mint']].map(([k, n]) => `<button data-op="${k}" class="${duneOp === k ? 'on' : ''}">${n}</button>`).join('')}</div><div id="d_body"></div>`;
    body.querySelectorAll('[data-op]').forEach((b) => { b.onclick = () => { duneOp = b.dataset.op; dunes(w); }; });
    if (duneOp === 'etch') etchPage(); else dunesMint();
  }

  function etchPage() {
    const f = (id, label, ph, more) => `<label class="f">${label}<input class="in" id="d_${id}" value="${esc(dune[id])}" placeholder="${ph}" autocomplete="off" spellcheck="false" ${more || ''}></label>`;
    $('d_body').innerHTML = `<div class="ibox card"><div class="cap1">Etch a dune</div>
      <p class="dim">The first to etch a name has it. Letters A to Z; press space between words and it becomes •.</p>
      ${f('name', 'Dune name', 'DOGE•TO•THE•MOON')}<div id="d_state"></div>
      <div class="row">${f('symbol', 'Symbol (one character)', '🐕', 'maxlength="4"')}${f('divisibility', 'Decimals, 0 to 38', '8', 'inputmode="numeric"')}${f('premine', 'Premine', '0')}</div>
      <div class="chips" id="d_emoji">${EMOJI.map((e) => `<button>${e}</button>`).join('')}</div>
      <div class="row" id="d_terms" ${dune.open ? '' : 'hidden'}>${f('amount', 'Amount per mint', '1000')}${f('cap', 'Number of mints', '21000')}</div>
      <details class="adv"><summary>When minting opens and closes</summary>
        <label class="dim"><input type="checkbox" id="d_open" ${dune.open ? 'checked' : ''}> Anyone can mint it (off: the premine is all there ever is)</label>
        <div id="d_when" ${dune.open ? '' : 'hidden'}><div class="row">${f('height_start', 'Opens at block', 'block')}${f('height_end', 'Closes at block', 'block')}</div>
        <div class="row">${f('offset_start', 'Opens … blocks after the etching', 'blocks')}${f('offset_end', 'Closes … blocks after the etching', 'blocks')}</div>
        <div class="dim">All empty: it is open from the etching until every mint is done.</div></div></details>
      ${toField('Send the premine to another wallet (empty: your own)')}${foot('Etch')}</div>`;
    let free = '', t = null;
    const req = () => Object.assign({ op: 'etch' }, dune);
    const price = () => {
      const ready = free && free === dune.name && (dune.open ? dune.amount && dune.cap : dune.premine);
      cost(ready ? [1] : [], () => ask('_ins_dune_quote', req()));
    };
    const check = async () => {
      free = '';
      price();
      const n = dune.name, state = (s, c) => { if ($('d_state')) $('d_state').innerHTML = s ? `<span class="${c}">${esc(s)}</span>` : ''; };
      if (!n || n.endsWith('•')) return state('');
      state(`Checking ${n}…`, 'dim');
      try {
        const r = await ask('_ins_dune_name', { name: n });
        if (dune.name !== n || !$('d_state')) return;
        if (!r.ok) return state(`${r.spaced_name}: ${r.why}.`, 'bad');
        free = n;
        state(`${r.spaced_name} is free.`, 'good');
        price();
      } catch (e) { if (dune.name === n) state(e.message, 'bad'); }
    };
    // Capitals, and one • between words; the caret stays where it was.
    const tidy = (s) => s.toUpperCase().replace(/[\s.·•]+/g, '•').replace(/[^A-Z•]/g, '').replace(/•{2,}/g, '•').replace(/^•/, '');
    const name = $('d_name');
    name.oninput = () => {
      const out = tidy(name.value);
      if (out !== name.value) { const c = tidy(name.value.slice(0, name.selectionStart)).length; name.value = out; name.setSelectionRange(c, c); }
      dune.name = out;
      free = '';
      $('i_go').disabled = true;
      clearTimeout(t);
      t = setTimeout(check, 450);
    };
    name.onchange = () => { if (name.value.endsWith('•')) { name.value = dune.name = name.value.replace(/•+$/, ''); clearTimeout(t); check(); } };
    for (const k of Object.keys(dune)) { const e = $('d_' + k); if (e && k !== 'name' && k !== 'open') e.oninput = () => { dune[k] = e.value.trim(); price(); }; }
    $('d_emoji').querySelectorAll('button').forEach((b) => { b.onclick = () => { $('d_symbol').value = dune.symbol = b.textContent; price(); }; });
    $('d_open').onchange = (e) => { dune.open = e.target.checked; $('d_terms').hidden = $('d_when').hidden = !dune.open; price(); };
    $('i_go').onclick = async () => { await send([], false, '', req()); if (!$('d_name')) dune = DUNE(); };
    if (dune.name) check();
  }

  function dunesMint() {
    $('d_body').innerHTML = `<div class="ibox card" id="t_form" hidden><div class="cap1">Mint <span id="t_what"></span></div><div id="d_say" class="dim"></div>
      <div class="row"><label class="f">How many mints<input class="in" id="d_n" value="1" inputmode="numeric" autocomplete="off"></label></div><div id="i_state"></div>${toField('Mint to another wallet (empty: your own)')}${foot('Mint')}</div>
      <div class="ibox card"><div class="cap1">Dunes open to mint</div><input class="in" type="search" id="t_find" placeholder="Search a dune name" autocomplete="off" spellcheck="false"><div id="t_list"></div><div class="row" id="t_pager"></div></div>`;
    let d = null;
    const left = (k) => { try { return k.terms.cap == null ? null : BigInt(k.terms.cap) - BigInt(k.mints || 0); } catch (e) { return null; } };
    const price = () => {
      const n = Number($('d_n').value), l = left(d), bad = !Number.isInteger(n) || n < 1 || n > 200 ? 'Between 1 and 200 mints in one go.' : l != null && BigInt(n) > l ? `Only ${l.toLocaleString()} mints are left.` : '';
      $('i_state').innerHTML = bad ? `<span class="bad">${bad}</span>` : `<span class="good">That is ${esc(many(plain(BigInt(d.terms.limit) * BigInt(n), d.divisibility)))} ${esc(d.spaced_name)}.</span>`;
      cost(bad ? [] : [1], () => ask('_ins_dune_quote', { op: 'mint', n }));
    };
    $('d_n').oninput = () => { $('i_go').disabled = true; price(); };
    $('i_go').onclick = () => send([], true, '', { op: 'mint', dune: d.id, n: Number($('d_n').value) });
    listOf({
      read: (q, _, at) => x('doge', 'explorer.dunes', { open: true, q: q || undefined, offset: at * 50, n: 50 }),
      none: (q) => (q ? 'No open dune matches.' : 'No dune is open to mint.'),
      foot: (r) => (r.open != null ? ` · ${Number(r.open).toLocaleString()}${r.open_more ? '+' : ''} open` : ''),
      row: (k) => {
        const l = left(k);
        let pct = 0;
        try { pct = Number(BigInt(k.mints) * 1000n / BigInt(k.terms.cap)) / 10; } catch (e) {}
        return [`${k.symbol || ''} ${k.spaced_name}`, `${many(plain(k.terms.limit, k.divisibility))} a mint · ${l == null ? 'no limit on mints' : `${l.toLocaleString()} mint${l === 1n ? '' : 's'} left · ${pct}% minted`} · ${k.id}`, pct];
      },
      choose: (k) => pick(k),
    });
    // (A dune asked for by an explorer page's Mint: chosen at once.)
    if (preDune) {
      const id = preDune;
      preDune = '';
      x('doge', 'explorer.dune', { id }).then((k) => { if (k && k.mint_open && $('t_form')) pick(k); else if ($('d_say')) { $('t_form').hidden = false; $('d_say').textContent = `${(k && k.spaced_name) || id} isn't open to mint now.`; } }).catch(() => {});
    }
    function pick(k) {
      {
        d = k;
        const l = left(k);
        $('t_form').hidden = false;
        $('t_what').textContent = `${k.symbol || ''} ${k.spaced_name}`;
        $('d_say').textContent = `Each mint gives ${many(plain(k.terms.limit, k.divisibility))}. ${l == null ? 'There is no limit on mints.' : `${l.toLocaleString()} mints are left.`} Several go as one transaction that makes their coins, then all the mints once a block has it.`;
        $('t_form').scrollIntoView({ block: 'nearest', behavior: 'smooth' });
        price();
      }
    }
  }

  // ---------------------------------------------------------------- jobs

  function stateOf(j) {
    const waits = j.total - j.mined;
    if (j.state === 'failed') return ['Not inscribed', j.why, 'bad'];
    if (j.state === 'refused') return ['Needs you', `${j.why}. Try again, or stop it to bring back what is locked.`, 'bad'];
    if (j.stopped) return j.state === 'sending' ? ['Stopping', 'The locked coins are on their way back to your wallet.', 'dim'] : ['Stopped', 'What was locked for the unsent pieces is back in your wallet.', 'dim'];
    if (j.state !== 'sending' && j.items.some((i) => i.dune)) return ['Done', j.items[0].kind === 'etch' ? 'The dune is in a block.' : `${j.items.filter((i) => i.kind === 'mint').length} in blocks.`, 'good'];
    if (j.state !== 'sending' && j.items.every((i) => !i.id || i.kind === 'post')) return ['Done', 'It is in a block.', 'good'];
    if (j.state !== 'sending') return ['Inscribed', j.items.length > 1 && j.items.every((i) => i.name === j.items[0].name) ? `${j.items.length}/${j.items.length}: all are in blocks.` : `All ${j.total} transactions are in blocks.`, 'good'];
    if (j.why) return ['Trying again', `${j.why}. It tries again by itself.`, 'dim'];
    // A run of one thing (mints): counted in those, not in their transactions.
    if (j.items.length > 1 && j.items.every((i) => i.name === j.items[0].name && i.id)) {
      const n = j.items.length, done = j.items.filter((i) => i.end <= j.mined).length, out = j.items.filter((i) => i.end <= j.offered).length;
      return [`${done}/${n}`, out < n ? `${out} of ${n} sent, ${done} in blocks. The rest go out as blocks take the earlier ones.` : `All ${n} sent, ${done} in blocks.`, 'dim'];
    }
    const next = j.items.find((i) => i.start === j.offered && i.after > j.mined);
    if (next) return ['Going out', `${j.offered} of ${j.total} sent. ${next.kind === 'mint' ? 'The mints go out once their coins are in a block' : `${next.name} waits until ${next.hold ? `${next.hold} is yours` : 'what it names is in a block'}`}.`, 'dim'];
    if (j.offered < j.total) return ['Going out', `${j.offered} of ${j.total} sent, ${j.mined} in blocks. The rest goes out as blocks take the earlier ones.`, 'dim'];
    return ['Sent', `Waiting for ${waits} of ${j.total} to get into a block.`, 'dim'];
  }

  /** Where a finished website or library opens. */
  function opens(j) {
    const d = j.items.find((i) => i.kind === 'site');
    if (!d || j.stopped || j.mined < j.total) return '';
    const url = d.hold ? sitePath(d.hold, '', j.chain) : `/lib/${j.chain}/~${d.id}/`;
    return `<div><a href="${esc(url)}" target="_blank"><b>Open ${esc(d.hold || j.title)}</b></a> <span class="dim">(arcades may take a few minutes to read it)</span></div>`;
  }

  /** A job of many of one thing (a run of mints): how many are in blocks, n/N, and each by its number once it is. */
  function many1(j) {
    const done = j.items.filter((i) => i.id && i.end <= j.mined);
    return `<div><b>${done.length}/${j.items.length}</b> <span class="dim">inscribed</span>${done.length ? ` · ${done.slice(0, 50).map((i) => `<a href="/_/inscription/${esc(i.id)}?chain=${esc(j.chain)}" title="${esc(i.id)}">#${j.items.indexOf(i) + 1}</a>`).join(' ')}${done.length > 50 ? ' …' : ''}` : ''}</div>`;
  }

  /** Download ids: a job's files in order (name, inscription id, type, size) as a JSON file. Plain files only. */
  const idFiles = (j) => j.items.filter((i) => i.id && !i.text && !['mint', 'name', 'deploy', 'token', 'etch', 'dune'].includes(i.kind));
  function downloadIds(j) {
    const doc = { run: j.title, chain: j.chain, files: idFiles(j).map((i, n) => ({ n: n + 1, file: i.name, id: i.id, type: i.ctype || i.type || '', bytes: i.bytes, state: i.end <= j.mined ? 'confirmed' : 'sending' })) };
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([JSON.stringify(doc, null, 2)], { type: 'application/json' }));
    a.download = `${String(j.title || 'run').replace(/[^\w.-]+/g, '-').replace(/-+/g, '-')}-ids.json`;
    document.body.append(a); a.click(); a.remove();
  }

  async function jobs() {
    body.innerHTML = '<div id="i_jobs"><div class="loading">…</div></div>';
    let last = '';
    const draw = async () => {
      if (document.hidden && last) return;
      let r;
      try { r = await ask('_ins_jobs', {}); } catch (e) { return; }
      const box = $('i_jobs');
      if (!box) return clearInterval(jobsTimer);
      const going = r.jobs.some((j) => j.state === 'sending' && j.offered < j.total);
      const h = `${going ? `<div class="notice">${r.background ? 'This goes on when you close the window: the icon by the clock shows how far it is.' : 'Keep the browser running until every piece is sent. Minimised is fine. To be able to close the window, turn on <b>Run in background</b> in <a href="#" data-set>Mesh &amp; settings</a>.'}</div>` : ''}
        ${r.jobs.map((j) => {
          const [s, why, cls] = stateOf(j), done = ['settled', 'stopped', 'failed'].includes(j.state);
          return `<div class="card job"><div class="h"><b>${esc(j.title)}</b><span class="${cls}">${s}</span></div><div class="bar"><i style="width:${100 * j.mined / j.total}%"></i><i style="width:${100 * (j.offered - j.mined) / j.total}%"></i></div><div class="${cls === 'good' ? 'dim' : cls}">${esc(why)}</div>
            <div class="dim">${esc(j.chain_name)} · ${new Date(j.at * 1000).toLocaleString()} · ${esc(j.fee)} ${esc(j.unit)} in fees</div>
            ${opens(j)}${j.state !== 'failed' && j.items.some((i) => i.tx) ? `<div>${j.items.filter((i) => i.tx && i.start < j.offered).slice(0, 20).map((i, n) => `<a href="/_/tx/${esc(j.chain)}/${esc(i.tx)}">${i.kind === 'mint' ? (j.total > 1 ? `Mint ${n}` : 'See the mint') : i.kind === 'etch' ? 'See the etching' : 'Their coins'}</a>`).join(' · ')}</div>` : j.state !== 'failed' && !j.stopped && j.items.length > 1 && j.items.every((i) => i.name === j.items[0].name) ? many1(j) : j.state !== 'failed' && !j.stopped ? `<div>${j.items.filter((i) => i.id).slice(0, 20).map((i) => `<a href="/_/inscription/${esc(i.id)}?chain=${esc(j.chain)}" title="${esc(i.id)}">${j.items.length > 1 ? esc(i.name) : 'See the inscription'}</a>`).join(' · ')}${j.mined < j.total ? ' <span class="dim">(shows once its pieces are in blocks)</span>' : ''}</div>` : ''}
            <div class="row" style="display:flex;gap:8px">${idFiles(j).length ? `<button class="btn ghost" data-ids="${esc(j.id)}" title="Each file's name and inscription id, in order, as a JSON file">Download ids</button>` : ''}${j.state === 'refused' ? `<button class="btn" data-retry="${esc(j.id)}">Try again</button>` : ''}${!j.stopped && ['sending', 'refused'].includes(j.state) && j.offered < j.total ? `<button class="btn ghost" data-stop="${esc(j.id)}">Stop</button>` : ''}${done ? `<button class="btn ghost" data-forget="${esc(j.id)}">Take off the list</button>` : ''}</div></div>`;
        }).join('') || '<div class="dim">Nothing inscribed from this browser yet.</div>'}<div id="i_msg" role="status"></div>`;
      if (h === last) return;
      box.innerHTML = last = h;
      const on = (a, what, sure) => box.querySelectorAll(`[data-${a}]`).forEach((b) => { b.onclick = async () => {
        if (sure && !confirm(sure)) return;
        b.disabled = true;
        try { await ask(what, { id: b.dataset[a] }); last = ''; draw(); } catch (e) { b.disabled = false; say('i_msg', e.message, 'bad'); }
      }; });
      box.querySelectorAll('[data-ids]').forEach((b) => { b.onclick = () => { const j = r.jobs.find((x) => x.id === b.dataset.ids); if (j) downloadIds(j); }; });
      on('retry', '_ins_retry');
      on('forget', '_ins_forget');
      on('stop', '_ins_stop', 'Stop this job? Pieces not sent yet never go out, so a file that is part way is not inscribed. What is locked for it comes back to your wallet; the fees already paid do not.');
      const set = box.querySelector('[data-set]');
      if (set) set.onclick = (e) => { e.preventDefault(); askBrowser('settings'); };
    };
    await draw();
    jobsTimer = setInterval(draw, 3000);
  }

  // ---------------------------------------------------------------- what this wallet holds

  async function mine() {
    if (!info.wallet.address) {
      body.innerHTML = `<div class="notice">Open your wallet to see what it holds. <button class="btn" id="i_open">${info.wallet.exists ? 'Open the wallet' : 'Make a wallet'}</button></div>`;
      $('i_open').onclick = () => askBrowser('wallet');
      const my = turn, t = setInterval(async () => {
        if (my !== turn) return clearInterval(t);
        try { const i = await ask('_ins_info', {}); if (i.wallet.address && my === turn) { clearInterval(t); page('mine'); } } catch (e) {}
      }, 2000);
      return;
    }
    const a = info.wallet.address, my = turn;
    body.innerHTML = '<div class="loading">Reading from the mesh…</div>';
    let r;
    try { r = await x(chain, 'explorer.held', { address: a }); } catch (e) { if (my === turn) body.innerHTML = fail(e, 'Inscriptions'); return; }
    if (my !== turn) return;
    const all = r.inscriptions || r.rows || r.items || [];
    body.innerHTML = `<div class="sub">Held by <a class="mono" href="/_/address/${esc(chain)}/${esc(a)}">${esc(a)}</a> on ${esc(C().name)}. New ones show once their pieces are in blocks.</div>
      ${all.length ? `<div class="grid">${all.slice(0, 200).map((i) => insCard(i, chain)).join('')}</div>` : '<div class="dim">No inscriptions in this wallet on this chain.</div>'}`;
  }

  const makers = MAKERS({ toField, nameOf, $, ask, size, TEXT, typeOf, nameOk, ends, cost, send, foot, say, C, chain: () => chain, info: () => info });

  return { page };
})();
