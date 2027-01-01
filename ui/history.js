// The History sidebar: a folder for each of the last seven days, then one for each week (Monday to Sunday, its days inside),
// a search, and what to clear: everything, a folder, one page, or the last minutes, hours or days.
'use strict';

const H = { open: new Set(['d0']), more: new Set(), q: '' };
const DAY = 86400000;
const dayOf = (t) => { const d = new Date(t); d.setHours(0, 0, 0, 0); return d; };
/** Days between two midnights (a day of 23 or 25 hours counts as one). */
const daysAgo = (d) => Math.round((dayOf(Date.now()) - d) / DAY);
const saveHistory = () => invoke('store_put', { name: 'history', value: S.history });

/** [{key, name, note, days: [{name, list}], n}], newest first. */
function historyFolders(list) {
  const out = [], by = new Map();
  for (const h of list) {
    const d = dayOf(h.at), ago = Math.max(0, daysAgo(d));
    const day = d.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long' });
    let key, name, note = '';
    if (ago < 7) {
      key = 'd' + ago;
      name = ago === 0 ? 'Today' : ago === 1 ? 'Yesterday' : d.toLocaleDateString([], { weekday: 'long' });
      note = d.toLocaleDateString([], { day: 'numeric', month: 'short' });
    } else {
      const mon = new Date(d); mon.setDate(d.getDate() - ((d.getDay() + 6) % 7));
      const sun = new Date(mon); sun.setDate(mon.getDate() + 6);
      key = 'w' + mon.getFullYear() + '-' + mon.getMonth() + '-' + mon.getDate();
      const f = (x, y) => x.toLocaleDateString([], { day: 'numeric', month: 'short', ...(y ? { year: 'numeric' } : {}) });
      name = `${f(mon)} – ${f(sun, sun.getFullYear() !== new Date().getFullYear())}`;
      note = 'week';
    }
    let g = by.get(key);
    if (!g) { by.set(key, (g = { key, name, note, days: [], n: 0 })); out.push(g); }
    let last = g.days[g.days.length - 1];
    if (!last || last.name !== day) g.days.push((last = { name: day, list: [] }));
    last.list.push(h);
    g.n++;
  }
  return out;
}

function histRow(h) {
  const web3 = String(h.url).startsWith(W3), c = web3 && ARC.ofUrl(h.url);
  return `<div class="it hrow"><span class="ht">${new Date(h.at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span>${c ? coinImg(c) : `<span class="hdot${web3 ? ' w3' : ''}"></span>`}<span class="grow" title="${esc(shown(h.url))}"><a data-open="${esc(h.url)}">${esc(h.title || shown(h.url))}</a><br><span class="muted">${esc(shown(h.url))}</span></span><button class="hx" data-act="hdrop" data-at="${h.at}" data-u="${esc(h.url)}" title="Take this out of your history">✕</button></div>`;
}

function historyHtml() {
  const q = H.q.trim().toLowerCase();
  const list = q ? S.history.filter((h) => `${h.title || ''} ${shown(h.url)}`.toLowerCase().includes(q)) : S.history;
  const set = S.settings.histClear || { n: 15, unit: 'minutes' };
  const folders = historyFolders(list).map((g) => {
    const open = !!q || H.open.has(g.key), week = g.key[0] === 'w';
    let left = H.more.has(g.key) ? Infinity : 200, body = '';
    if (open) for (const d of g.days) {
      if (left <= 0) break;
      body += (week ? `<div class="hday">${esc(d.name)}</div>` : '') + d.list.slice(0, left).map(histRow).join('');
      left -= d.list.length;
    }
    if (open && left < 0) body += `<a class="hmore" data-act="histmore" data-k="${g.key}">Show all ${g.n.toLocaleString()}</a>`;
    return `<div class="hf${open ? ' open' : ''}"><div class="hh"><button data-act="hfold" data-k="${g.key}" aria-expanded="${open}"><span class="tw">▸</span>${week ? '📅' : '📁'} <b>${esc(g.name)}</b> <span class="muted">${esc(g.note)}</span><span class="hn">${g.n.toLocaleString()}</span></button>${q ? '' : `<button class="hx" data-act="hclearf" data-k="${g.key}" title="Clear this folder">✕</button>`}</div>${open ? `<div class="list">${body}</div>` : ''}</div>`;
  }).join('');
  return `<div class="sh"><h2>History</h2></div>
    <input class="field" id="h_find" placeholder="Search your history" value="${esc(H.q)}" autocomplete="off" spellcheck="false">
    <div class="hclear"><span class="muted">Clear the last</span><input class="field" id="h_n" type="number" min="1" max="9999" value="${esc(set.n)}" aria-label="How many"><select class="field" id="h_unit" aria-label="Of what">${['minutes', 'hours', 'days'].map((u) => `<option${u === set.unit ? ' selected' : ''}>${u}</option>`).join('')}</select><button class="btn grey" data-act="hclearlast">Clear</button><button class="btn grey" data-act="clearhist">Clear all</button></div>
    ${folders || `<div class="muted">${q ? 'Nothing you opened matches that.' : 'Pages you open show here. Private tabs leave nothing.'}</div>`}`;
}

async function histKeep(keep, said) {
  const was = S.history.length;
  S.history = S.history.filter(keep);
  const n = was - S.history.length;
  await saveHistory();
  if (said) toast(n ? `${n.toLocaleString()} page${n === 1 ? '' : 's'} cleared from your history` : 'There was nothing to clear');
  renderSide();
}

document.addEventListener('input', (e) => { if (e.target.id === 'h_find') { H.q = e.target.value; renderSide(); } });
document.addEventListener('change', (e) => {
  if (e.target.id !== 'h_n' && e.target.id !== 'h_unit') return;
  S.settings.histClear = { n: Math.min(9999, Math.max(1, Math.round(+$('h_n').value) || 15)), unit: $('h_unit').value };
  saveSettings();
});

const HACTS = {
  hfold(d) { if (!H.open.delete(d.k)) H.open.add(d.k); renderSide(); },
  histmore(d) { H.more.add(d.k); renderSide(); },
  hdrop(d) { return histKeep((h) => !(h.at === +d.at && h.url === d.u)); },
  async hclearf(d) {
    const g = historyFolders(S.history).find((x) => x.key === d.k);
    if (!g || !(await ask(`Clear ${g.name}?`, `${g.n.toLocaleString()} page${g.n === 1 ? '' : 's'} leave your history. Logins and downloads stay.`, 'Clear', true))) return;
    const gone = new Set(g.days.flatMap((x) => x.list));
    return histKeep((h) => !gone.has(h), true);
  },
  hclearlast() {
    const n = Math.min(9999, Math.max(1, Math.round(+$('h_n').value) || 0)), u = $('h_unit').value;
    const from = Date.now() - n * { minutes: 60000, hours: 3600000, days: DAY }[u];
    return histKeep((h) => h.at < from, true);
  },
  async clearhist() {
    if (!S.history.length) return toast('Your history is empty');
    if (S.side !== 'history') openSide('history');
    if (await ask('Clear all your history?', `All ${S.history.length.toLocaleString()} pages leave your history. Logins, favourites and downloads stay.`, 'Clear all', true)) return histKeep(() => false, true);
  },
};
