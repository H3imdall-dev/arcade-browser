// The loading box: how far an on-chain site's pieces are. On the loading page (load.html) it opens the site, at the same
// address, once they are all here; our app page uses it for the frame it puts an app in (loadPieces).
function loadPieces(box, path, name, open, start) {
  const el = (t, c) => Object.assign(document.createElement(t), { className: c || '' });
  const ring = el('div', 'ring'), title = el('b'), say = el('p'), track = el('div', 'track'), bar = el('i'), acts = el('div', 'acts');
  ring.append(Object.assign(new Image(), { src: '/_static/logo.png', alt: '' }));
  track.append(bar);
  title.textContent = name;
  say.setAttribute('role', 'status');
  box.replaceChildren(ring, title, say, track, acts);
  say.textContent = 'Asking the mesh…';
  const began = Date.now();
  const size = (n) => n < 1e6 ? Math.max(1, Math.round(n / 1e3)) + ' KB' : (n / 1e6).toFixed(1) + ' MB';
  let over = false, offered = '';
  const ask = (more) => fetch('/_load?u=' + encodeURIComponent(path) + (more || ''), { cache: 'no-store' }).then((r) => r.json());
  const offer = (what) => {
    if (offered === what) return;
    offered = what;
    const b = (text, f, main) => { const x = el('button', main ? 'main' : ''); x.textContent = text; x.onclick = f; return x; };
    const now = b('Open it now', () => ask('&go=1').then(done, done));
    const again = b('Try again', () => { box.classList.remove('held'); offer(''); ask('&again=1').then(step, later); }, true);
    acts.replaceChildren(...(what === 'missing' ? [again, now] : what === 'slow' ? [now] : []));
  };
  const done = () => { if (!over) { over = true; open(); } };
  const later = () => setTimeout(() => ask().then(step, later), 400);
  const step = (s) => {
    if (over) return;
    if (s.ready && !s.missing) return done();
    const bytes = s.bytes ? size(s.bytes) : '';
    if (s.ready) {
      box.classList.add('held');
      say.textContent = s.missing === 1 ? 'One piece didn’t come. The site may not work without it.' : s.missing + ' pieces didn’t come. The site may not work without them.';
      return offer('missing');
    }
    say.textContent = !s.main ? (bytes ? 'Fetching it from the mesh · ' + bytes : 'Asking the mesh…') : s.done + ' of ' + s.total + ' pieces' + (bytes ? ' · ' + bytes : '');
    bar.style.width = s.main ? Math.round(100 * s.done / s.total) + '%' : '6%';
    if (s.main && Date.now() - began > 10000) offer('slow');
    later();
  };
  ask(start ? '&start=1' : '').then(step, later);
}
if (document.getElementById('load')) {
  const p = decodeURIComponent(location.pathname), part = p.split('/').filter(Boolean);
  const name = part[0] === 'site' ? part[2] || 'This site' : 'This inscription';
  document.title = name;
  loadPieces(document.getElementById('load'), location.pathname + location.search, name, () => location.reload());
}
