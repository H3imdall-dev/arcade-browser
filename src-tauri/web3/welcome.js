// The welcome tab (arcade://welcome): a guide to the browser, with live status and buttons that act on the browser
// itself (through the wallet scheme's `_ui`, our pages only).
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const UI = 'http://arcadewallet.localhost/_ui';

  function ui(what, extra) {
    return fetch(UI, { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify(Object.assign({ do: what }, extra || {})) })
      .then((r) => r.json())
      .then((j) => { if (j && j.error) throw new Error(j.error); return j ? j.result : null; });
  }

  let toastT = null;
  function toast(msg) {
    const t = $('toast');
    t.textContent = msg;
    t.hidden = false;
    clearTimeout(toastT);
    toastT = setTimeout(() => { t.hidden = true; }, 2600);
  }

  // ---- live status and the checklist

  function set(id, led, value) {
    const el = $(id);
    el.querySelector('.led').className = 'led ' + led;
    el.querySelector('.v').textContent = value;
  }

  function done(id, yes) { $(id).classList.toggle('done', !!yes); }

  async function refresh() {
    let s;
    try { s = await ui('state'); } catch (e) { return; }
    const m = s.mesh || {};
    if (m.state === 'linked') set('st-mesh', m.local ? 'on' : 'far', m.local ? 'Linked to your own arcade' : 'Linked to an arcade' + (m.node_version ? ' · Arcade ' + m.node_version : ''));
    else if (m.state === 'offline') set('st-mesh', 'off', 'No arcade reachable yet');
    else set('st-mesh', 'wait', 'Connecting…');
    const w = s.wallet || {};
    if (!w.exists) set('st-wallet', 'off', 'None yet: make or import one');
    else if (w.locked) set('st-wallet', 'far', 'Ready (locked)');
    else set('st-wallet', 'on', 'Ready (unlocked)');
    if (m.handle) set('st-name', 'on', '@' + m.handle + ', proven');
    else if (w.tag && m.handle_why) set('st-name', 'off', '@' + w.tag + ': ' + m.handle_why);
    else if (w.tag) set('st-name', 'far', '@' + w.tag + ', checking on the mesh…');
    else set('st-name', 'off', 'Not set');
    done('s-mesh', m.state === 'linked');
    done('s-wallet', w.exists);
    done('s-name', !!m.handle);
    done('s-profile', !!m.handle && !!s.profiled);
    done('s-web3', localStorage.getItem('triedWeb3') === '1');
    $('keep').checked = s.welcome !== false;
  }
  refresh();
  setInterval(refresh, 3000);

  $('keep').addEventListener('change', (e) => {
    ui(e.target.checked ? 'welcome-on' : 'welcome-off')
      .then(() => toast(e.target.checked ? 'This tab opens each time the browser starts.' : 'Not opened at start any more. Open it from ≡ → Welcome & help.'))
      .catch((err) => toast(String(err.message || err)));
  });

  // ---- buttons that act on the browser

  document.addEventListener('click', (e) => {
    const b = e.target.closest('[data-ui]');
    if (!b) return;
    const what = b.dataset.ui;
    if (what === 'web3') localStorage.setItem('triedWeb3', '1');
    ui(what, b.dataset.url ? { url: b.dataset.url } : null).catch((err) => toast(String(err.message || err)));
  });

  // ---- Arcade V1's downloads: read when asked, so they are always the newest there are

  const GET = 'https://arcade-nodes.com/run.html', LINE = 'curl -fsSL https://arcade-nodes.com/install.sh | bash';
  const CHIP = { 'windows-x86_64': 'Windows 10 or 11, 64-bit', 'linux-x86_64': 'Intel or AMD', 'linux-aarch64': 'ARM', 'macos-aarch64': 'Apple silicon (M1 or newer)', 'macos-x86_64': 'Intel Mac' };
  const HOW = {
    windows: { files: ['windows-x86_64'], page: '#windows', steps: ['Download the ZIP, right-click it and choose <b>Extract All</b>.', 'Open <b>Install.exe</b> in the folder. It isn\'t signed with a Windows certificate yet, so Windows may warn you: press <b>More info</b>, then <b>Run anyway</b>.', 'Open <b>Arcade V1.0</b> from the Start menu.'] },
    linux: { files: ['linux-x86_64', 'linux-aarch64'], page: '', line: 'It builds the newest version on your computer, which takes 10 to 20 minutes, and may ask for your password once.', steps: ['Open a terminal, paste the line above and press Enter.', 'Open <b>Arcade V1.0</b> from your app menu.'], own: 'Or download a ready-made version, unpack it, and run <code>bash scripts/install-linux.sh --prebuilt .</code> in its folder:' },
    mac: { files: ['macos-aarch64', 'macos-x86_64'], page: '#mac', line: 'It picks the right version for your Mac and installs it in about a minute.', steps: ['Open <b>Terminal</b>, paste the line above and press Enter.', 'Open <b>Arcade V1.0</b> from the Applications folder in your home folder. If macOS says it can\'t check the app: System Settings, Privacy &amp; Security, <b>Open Anyway</b>.'], own: 'Or download it, unpack it, and run <code>bash scripts/install-macos.sh</code> in its folder:' },
  };
  let files = null, osPick = '';
  function drawGet(err) {
    const h = HOW[osPick], out = $('getout');
    const list = !files ? (err ? `<p>The downloads can't be read just now (${esc(err)}). The install page has them too.</p>` : '<p class="dim">Looking up the newest downloads…</p>')
      : h.files.filter((f) => files.files[f]).map((f) => {
        const d = files.files[f];
        return `<div class="getrow"><button class="${h.line ? '' : 'pri'}" data-ui="web2" data-url="${esc(d.url)}">Download for ${CHIP[f]}</button><span class="dim">${esc(d.version)} · ${Math.round(d.bytes / 1e6)} MB<br><span class="sha" title="Compare it with the file's own if you want to check your download">SHA-256 ${esc(d.sha256)}</span></span></div>`;
      }).join('') || '<p>No download with a valid Arcade signature is listed for this system right now. See the install page.</p>';
    const old = files && h.files.some((f) => files.files[f] && files.files[f].version !== files.version);
    out.innerHTML = `${h.line ? `<div class="getline"><code>${esc(LINE)}</code><button data-copy>Copy</button></div><p class="dim">${h.line}</p>` : list}
      <ol class="tight">${h.steps.map((s) => `<li>${s}</li>`).join('')}<li>Make a wallet, claim your @name, then install a chain in <b>Chains &amp; Coins</b>. <b>Earn ARCADE</b> is on by itself for chains you keep in full.</li></ol>
      ${h.line ? `<p>${h.own}</p>${list}` : ''}
      ${old ? `<p class="dim">The newest Arcade is ${esc(files.version)}. A ready-made download can be older: turn on automatic updates in Arcade's Options and it brings itself up to date.</p>` : ''}
      ${files ? '<p class="dim">From arcade-nodes.com. This browser checked that Arcade\'s release key signed these checksums.</p>' : ''}
      <button data-ui="web2" data-url="${GET + h.page}">Open the full install page</button>`;
  }
  $('getv1').addEventListener('click', () => {
    const b = $('getbox');
    b.hidden = !b.hidden;
    $('getv1').setAttribute('aria-expanded', String(!b.hidden));
  });
  $('getos').addEventListener('click', async (e) => {
    const b = e.target.closest('[data-os]');
    if (!b) return;
    osPick = b.dataset.os;
    document.querySelectorAll('#getos button').forEach((x) => x.classList.toggle('on', x === b));
    drawGet();
    if (files) return;
    try {
      const r = await (await fetch('http://arcadewallet.localhost/_arcade_get', { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: '{}' })).json();
      if (r.error) throw new Error(r.error);
      files = r.result;
      drawGet();
    } catch (err) { drawGet(String(err.message || err)); }
  });
  $('getout').addEventListener('click', (e) => {
    if (e.target.closest('[data-copy]')) navigator.clipboard.writeText(LINE).then(() => toast('Copied. Paste it in a terminal.'), () => toast('Select the line and press Ctrl+C.'));
  });

  // ---- the toolbar tour

  const TIPS = {
    tabs: '<b>Tabs.</b> Each tab is its own page, Web2 or Web3. Web3 tabs have the half-blue, half-gold icon. Click × to close; Ctrl+Tab moves between them.',
    newtab: '<b>New tab</b> (Ctrl+T) opens the start page: search, type an address, or pick a favourite.',
    nav: '<b>Back, forward, reload</b>, as in any browser (Alt+← / Alt+→, F5).',
    home: '<b>Home</b> takes the tab to the homepage, Arcade Web3.',
    mode: '<b>The Web2 / Web3 switch.</b> Web2 is the everyday internet. Web3 looks things up on the chains through the Arcade mesh: the bar turns gold.',
    chain: '<b>The chain picker</b> (Web3 only) sets which chain an address, txid, block number or $token is looked up on. Each tab keeps its own.',
    addr: '<b>The address bar.</b> Type a website or a search in Web2. In Web3, type a name like heimdall.doge, an @name, a block number, a txid, an address or a $token. See "What can I type?" below.',
    star: '<b>Favourites.</b> ☆ keeps this page (Ctrl+D); ★ means it\'s kept. Favourites show on the bar under the address bar and on the start page.',
    dot: '<b>The mesh dot.</b> Green: linked to the arcade on this computer. Gold: linked to an arcade elsewhere. Grey: connecting. Red: none reachable. Click it for Mesh & settings.',
    wallet: '<b>Your wallet</b> opens in the sidebar: make or import a wallet, see balances on every chain, receive, send, and set your @name. Sites\' requests appear here too.',
    menu: '<b>The menu</b>: new and private tabs, save, print, find, zoom, the favourites bar, history, downloads, connected sites, mesh & settings, and this guide.',
  };
  $('mock').addEventListener('click', (e) => {
    const el = e.target.closest('[data-tip]');
    if (!el) return;
    document.querySelectorAll('.mock .sel').forEach((x) => x.classList.remove('sel'));
    el.classList.add('sel');
    $('tipbox').innerHTML = TIPS[el.dataset.tip] || '';
  });

  // ---- what the address bar opens (the same rules as the browser's)

  let tryMode = 'web3';
  function explain(q, mode, chain, said) {
    q = q.trim();
    if (!q) return null;
    const c = (ARC.of(chain) || {}).name || chain;
    if (/^arcade:\/\/welcome$/i.test(q)) return { what: 'this <b>welcome guide</b>', path: null };
    if (/^web3:\/\/store$/i.test(q)) return { what: 'the <b>App Store</b>', path: '/_/store' };
    if (/^web3:\/\/inscribe$/i.test(q)) return { what: 'the <b>Inscribe</b> page', path: '/_/inscribe' };
    if (/^https?:\/\//i.test(q)) return { what: 'the website <b>' + esc(q) + '</b>', web: q };
    // "doge/heimdall.doge": that chain, in Web3, from either mode.
    const on = ARC.split(q);
    if (on.chain) return explain(on.rest, 'web3', on.chain, true);
    const bare = /^[a-z0-9-]+(\.[a-z0-9-]+)+$/i.test(q.split('/')[0]) && !/\.mesh$/i.test(q.split('/')[0]);
    const looksSite = /^[a-z0-9-]+(\.[a-z0-9-]+)+(\/.*)?$/i.test(q);
    if (mode === 'web2') {
      if (looksSite && /\.(doge|pep|ltc|dgb|arc|lky|bel)$/i.test(q.split('/')[0])) return { what: 'nothing yet: that looks like an on-chain name, and a name can be on any chain. Type the chain first, like <b>' + esc(chain + '/' + q) + '</b>', path: null };
      if (looksSite) return { what: 'the website <b>https://' + esc(q) + '</b>', web: 'https://' + q };
      return { what: 'a <b>web search</b> (DuckDuckGo) for “' + esc(q) + '”', web: null };
    }
    if (/^@[a-z0-9_.-]+$/i.test(q)) return { what: 'the <b>@name ' + esc(q.slice(1)) + '</b>: their profile and home address', path: '/_/tag/' + q.slice(1).toLowerCase() };
    if (/^\$\S+$/.test(q)) return { what: 'the token <b>' + esc(q.slice(1)) + '</b> on ' + c, path: `/_/token/${chain}/${encodeURIComponent(q.slice(1).toLowerCase())}` };
    if (/^[0-9a-f]{64}i\d+$/i.test(q)) return { what: 'that <b>inscription</b> on ' + c, path: '/_/inscription/' + q.toLowerCase() + '?chain=' + chain };
    if (/^[0-9a-f]{64}$/i.test(q)) return { what: 'that <b>transaction</b> on ' + c, path: `/_/tx/${chain}/${q.toLowerCase()}` };
    if (/^#\d+$/.test(q)) return { what: '<b>inscription number ' + q.slice(1) + '</b> on ' + c, path: '/_/inscription/' + q.slice(1) + '?chain=' + chain };
    if (/^\d+$/.test(q)) return { what: '<b>block ' + Number(q).toLocaleString() + '</b> of ' + c, path: `/_/block/${chain}/${q}` };
    if (bare && said) return { what: 'the <b>name site ' + esc(q.toLowerCase()) + '</b> on ' + c + ', served from the chain', path: sitePath(q, '', chain) };
    if (bare) return { what: 'nothing yet: a name can be on any chain, so type the chain first, like <b>' + esc(chain + '/' + q) + '</b>', path: null };
    if (looksSite) { const [n, ...p] = q.split('/'); return { what: 'the <b>name site ' + esc(n.toLowerCase()) + '</b>, served from the chain', path: sitePath(n, p.join('/'), chain) }; }
    if (/^[a-zA-Z0-9]{25,74}$/.test(q)) return { what: 'the <b>address</b> on ' + c + ': its balance, NFTs, tokens, names and history', path: `/_/address/${chain}/${q}` };
    return { what: 'a <b>search</b> on ' + c + ' for “' + esc(q) + '”', path: `/_/search/${chain}/${encodeURIComponent(q)}` };
  }
  function esc(s) { return String(s).replace(/[&<>"]/g, (ch) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[ch])); }

  let tryTarget = null;
  function tryUpdate() {
    const r = explain($('tryq').value, tryMode, $('trychain').value);
    tryTarget = r;
    $('tryout').innerHTML = r ? 'Opens ' + r.what + '.' : 'Type above, or pick an example:';
    $('trygo').disabled = !r || (!r.path && !r.web);
  }
  $('tryq').addEventListener('input', tryUpdate);
  $('trychain').addEventListener('change', tryUpdate);
  $('tryq').addEventListener('keydown', (e) => { if (e.key === 'Enter' && !$('trygo').disabled) $('trygo').click(); });
  $('trymode').addEventListener('click', (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    tryMode = b.dataset.m;
    document.querySelectorAll('#trymode button').forEach((x) => x.classList.toggle('on', x === b));
    $('trychain').disabled = tryMode === 'web2';
    tryUpdate();
  });
  $('examples').addEventListener('click', (e) => {
    const b = e.target.closest('[data-ex]');
    if (!b) return;
    $('tryq').value = b.dataset.ex;
    if (tryMode !== 'web3') $('trymode').querySelector('[data-m=web3]').click(); else tryUpdate();
  });
  $('trygo').addEventListener('click', () => {
    const r = tryTarget;
    if (!r) return;
    if (r.path) { localStorage.setItem('triedWeb3', '1'); ui('web3', { url: r.path }).catch((err) => toast(String(err.message || err))); }
    else if (r.web) ui('web2', { url: r.web }).catch((err) => toast(String(err.message || err)));
  });

  // ---- the wallet demo: this page asks as any website would

  function demoSay(cls, text) { const o = $('demoout'); o.className = 'demoout ' + cls; o.textContent = text; }
  $('democonnect').addEventListener('click', async () => {
    if (!window.arcade) return demoSay('no', 'The wallet routes are not available in this tab.');
    demoSay('', 'Asked: look at the wallet sidebar…');
    try {
      const r = await window.arcade.connect({ chain: 'doge' });
      demoSay('ok', 'Connected. This page now sees your Dogecoin address:\n' + r.address);
    } catch (e) {
      demoSay('no', e.code === 4001 ? 'You cancelled. Nothing was shared.' : String(e.message || e));
    }
  });
  $('demosign').addEventListener('click', async () => {
    if (!window.arcade) return demoSay('no', 'The wallet routes are not available in this tab.');
    demoSay('', 'Asked: look at the wallet sidebar…');
    try {
      const r = await window.arcade.signMessage('Hello from the Arcade Browser welcome page', { chain: 'doge' });
      demoSay('ok', 'Signed by ' + r.address + ':\n' + r.signature);
    } catch (e) {
      demoSay('no', e.code === 4001 ? 'You cancelled. Nothing was signed.' : String(e.message || e));
    }
  });

  // ---- search the guide

  const sections = [...document.querySelectorAll('main section')];
  const tocLinks = [...document.querySelectorAll('#toc a')];
  $('find').addEventListener('input', () => {
    const q = $('find').value.trim().toLowerCase();
    for (const s of sections) {
      const hit = !q || s.dataset.k.includes(q) || s.textContent.toLowerCase().includes(q);
      s.classList.toggle('hide', !hit);
      const a = tocLinks.find((l) => l.getAttribute('href') === '#' + s.id);
      if (a) a.classList.toggle('hide', !hit);
      if (hit && q) s.querySelectorAll('details').forEach((d) => { if (d.textContent.toLowerCase().includes(q)) d.open = true; });
    }
  });
  $('find').addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { $('find').value = ''; $('find').dispatchEvent(new Event('input')); }
    if (e.key === 'Enter') { const s = sections.find((x) => !x.classList.contains('hide')); if (s) s.scrollIntoView(); }
  });

  // ---- the contents follow the scroll

  const io = new IntersectionObserver((entries) => {
    for (const en of entries) {
      if (!en.isIntersecting) continue;
      tocLinks.forEach((l) => l.classList.toggle('on', l.getAttribute('href') === '#' + en.target.id));
    }
  }, { rootMargin: '-20% 0px -70% 0px' });
  sections.forEach((s) => io.observe(s));
})();
// A name site's address on the arcade: /site/<chain>/<name>/<page> (Arcade's namesites route), on the chain given:
// the same name can be on any chain. .mesh names are the mesh's own and have none.
function sitePath(name, rest, chain) {
  const n = name.toLowerCase();
  return '/site/' + encodeURIComponent(n.endsWith('.mesh') ? '' : chain || '') + '/' + n + '/' + (rest || '');
}

