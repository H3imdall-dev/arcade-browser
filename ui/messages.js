// The wallet's Messages page (Arcade's Messages tab: private messages and groups, sealed on the ARCADE chain; the work is
// in src/messages.rs), and the people suggested while an @name is typed in the address bar.
'use strict';

// {view, open: {peer} or {group}, th: the open conversation, making: 'new' | 'group' | 'add', ...}
const freshMail = () => ({ st: null, err: '', loading: false, at: 0, view: 'chats', open: null, th: null, making: null, info: false, edit: null, msg: '', tone: '', busy: '', drafts: {}, file: null, fileMsg: '', quote: null, pick: new Set(), find: '', stick: true });
let M = freshMail();
const MPICS = new Map(); // a message's picture, while the browser runs
const keyOf = (o) => (o ? o.group || o.peer || '' : '');
const draftKey = () => (M.open ? keyOf(M.open) : 'new');
const whoName = (p) => (p ? (p.tag ? '@' + p.tag : p.name || (p.address ? p.address.slice(0, 10) + '…' : p.fingerprint || 'someone')) : 'someone');
const mail = (what, args) => invoke('msg', { what, args: args || null });
const mwhen = (t) => {
  if (!t) return '';
  const d = new Date(t * 1000);
  return d.toDateString() === new Date().toDateString() ? d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : d.toLocaleDateString([], { day: 'numeric', month: 'short' });
};
const unreadAll = () => (M.st ? M.st.unread.chats + M.st.unread.groups + M.st.unread.requests : 0);

function mailBadge() {
  const n = unreadAll();
  if (n) $('walletbtn').dataset.n = n > 99 ? '99+' : n; else delete $('walletbtn').dataset.n;
}

/** Reads what is new: at once when the page is opened, then by itself while the wallet is open. */
async function loadMail(whole) {
  const m = M;
  if (m.loading || !walletView.addrs) return;
  m.loading = true;
  m.at = Date.now();
  if (whole) { m.msg = 'Reading every message again…'; m.tone = 'wait'; }
  try {
    if (!m.st) { const st = await mail('state'); if (m === M && st) { m.st = st; mailBadge(); renderSide(); } }
    if (!S.mesh.handle) return;
    const before = unreadAll();
    const st = await mail('check', { whole: !!whole });
    if (m !== M || !st) return;
    m.st = st;
    m.err = st.why || '';
    if (whole) m.msg = '';
    if (st.contacts.length || !st.why) keepPeople(st.contacts);
    const n = unreadAll(), here = S.side === 'wallet' && walletView.tab === 'messages';
    if (m.open && here && st.new) await openMail(m.open, true);
    else if (n > before && st.new && m.told) toast(`New message${n - before > 1 ? 's' : ''}: open your wallet's Messages`, 5000);
    m.told = true;
  } catch (e) {
    if (m === M) { m.err = String(e); if (whole) m.msg = ''; }
    if (/wallet is locked/.test(String(e))) refreshWallet();
  } finally { m.loading = false; }
  if (m !== M) return;
  mailBadge();
  renderSide();
}
setInterval(() => {
  if (!walletView.addrs || !S.mesh.handle || M.busy) return;
  const here = S.side === 'wallet' && walletView.tab === 'messages' && !document.hidden;
  if (Date.now() - M.at > (here ? 20000 : 90000)) loadMail();
}, 5000);

async function openMail(o, quiet) {
  const m = M;
  if (!quiet) { saveDraft(); Object.assign(m, { open: o, th: null, making: null, info: false, edit: null, msg: '', file: null, fileMsg: '', quote: null, stick: true }); $('sidebody').scrollTop = 0; renderSide(); }
  try {
    const th = await mail('thread', o);
    if (m !== M || keyOf(m.open) !== keyOf(o)) return;
    m.th = th;
    const l = m.st && (o.group ? m.st.groups.find((g) => g.id === o.group) : [...m.st.chats, ...m.st.requests].find((c) => c.peer === o.peer));
    if (l && l.unread) { m.st.unread[o.group ? 'groups' : m.st.requests.includes(l) ? 'requests' : 'chats'] -= l.unread; l.unread = 0; mailBadge(); }
  } catch (e) { if (m === M) { m.msg = String(e); m.tone = ''; } }
  renderSide();
}

// ---------------------------------------------------------------- what is being written

const boxId = () => 'm_text_' + draftKey().slice(0, 16);
function saveDraft() { const t = $(boxId()); if (t) M.drafts[draftKey()] = t.value; }
/** After the panel is drawn: the draft back in its box, the conversation where it was. */
function afterSide(was) {
  const t = $(boxId());
  if (t && !t.value && M.drafts[draftKey()]) t.value = M.drafts[draftKey()];
  const l = $('m_thread');
  if (l) l.scrollTop = was && was.k === l.dataset.k && !was.end ? was.top : l.scrollHeight;
}
const threadAt = () => { const l = $('m_thread'); return l ? { k: l.dataset.k, top: l.scrollTop, end: l.scrollHeight - l.scrollTop - l.clientHeight < 40 } : null; };

let quoteTimer = null;
const askArgs = () => ({ text: M.drafts[draftKey()] || '', file: M.file ? { name: M.file.name, type: M.file.type, size: M.file.size } : null, group: M.open && M.open.group ? M.open.group : undefined });
async function quoteNow() {
  const m = M, k = draftKey(), a = askArgs();
  if (!a.text.trim() && !a.file) { m.quote = null; return null; }
  const q = await mail('quote', a);
  if (m !== M || k !== draftKey()) return null;
  m.quote = q;
  return q;
}
function showCost() {
  const c = $('m_cost');
  if (c) c.textContent = costLine();
}
const costLine = () => (M.quote ? `About ${arcs(M.quote.cost)} ARCADE${M.quote.txs > 2 ? `, in ${M.quote.txs} pieces` : ''}` : 'Each message costs a little ARCADE.');
document.addEventListener('input', (e) => {
  if (/^m_text_/.test(e.target.id)) {
    M.drafts[draftKey()] = e.target.value;
    clearTimeout(quoteTimer);
    quoteTimer = setTimeout(() => quoteNow().then(showCost, () => {}), 400);
  }
  if (e.target.id === 'm_to' || e.target.id === 'm_find') { M.find = e.target.value; renderSide(); }
});
document.addEventListener('change', async (e) => {
  if (e.target.id === 'm_file' && e.target.files[0]) {
    const m = M, f = e.target.files[0];
    m.fileMsg = '';
    try { m.file = await readAttachment(f); } catch (x) { m.file = null; m.fileMsg = String((x && x.message) || x); }
    if (m !== M) return;
    saveDraft();
    renderSide();
    await quoteNow().catch((x) => { m.fileMsg = String(x); });
    renderSide();
  }
  if (e.target.id === 'm_gpic' && e.target.files[0]) {
    const img = await createImageBitmap(e.target.files[0]).catch(() => null);
    if (!img) { M.msg = 'That picture could not be read.'; M.tone = ''; return renderSide(); }
    const c = document.createElement('canvas'), n = Math.min(img.width, img.height);
    c.width = c.height = 64;
    c.getContext('2d').drawImage(img, (img.width - n) / 2, (img.height - n) / 2, n, n, 0, 0, 64, 64);
    groupDo('update', { changes: { picture: c.toDataURL('image/jpeg', 0.7) } }, 'Change the group’s picture?', 'Everyone in the group sees it.', 'Change it');
  }
});

/** A file as it is sent: a picture made small enough to cost little on the chain, anything else as it is (60 kB at most). */
async function readAttachment(f) {
  let blob = f, name = f.name, type = f.type || 'application/octet-stream';
  if (/^image\/(png|jpeg|webp|bmp|avif)$/.test(f.type) && f.size > 9000) {
    const img = await createImageBitmap(f).catch(() => { throw new Error('That picture could not be read.'); });
    for (const [side, q] of [[640, 0.7], [480, 0.6], [400, 0.5], [320, 0.45], [240, 0.4]]) {
      const k = Math.min(1, side / Math.max(img.width, img.height)), c = document.createElement('canvas');
      c.width = Math.max(1, Math.round(img.width * k)); c.height = Math.max(1, Math.round(img.height * k));
      c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
      blob = await new Promise((r) => c.toBlob(r, 'image/webp', q));
      if (blob.size <= 9000) break;
    }
    type = 'image/webp';
    name = name.replace(/\.[^.]*$/, '') + '.webp';
  }
  if (blob.size > 60000) throw new Error('Pick a file under 60 kB: it is kept on the chain.');
  const url = await new Promise((r, no) => { const x = new FileReader(); x.onload = () => r(x.result); x.onerror = no; x.readAsDataURL(blob); });
  return { name, type, size: blob.size, data: url.slice(url.indexOf(',') + 1) };
}

async function sendMail() {
  const m = M;
  if (m.busy) return;
  saveDraft();
  const to = m.open ? m.open.peer : (($('m_to') && $('m_to').value) || '').trim();
  const text = (m.drafts[draftKey()] || '').trim();
  const say = (t, tone = '') => { m.msg = t; m.tone = tone; renderSide(); };
  if (!m.open && !to) return say('Who to? Type an @name, or pick someone below.');
  if (!text && !m.file) return say('Write something first.');
  m.busy = 'send';
  say('Working out the cost…', 'wait');
  try {
    if (!m.open) await mail('who', { name: to });
    const q = await quoteNow();
    if (m !== M || !q) return;
    if (m.st && m.st.have != null && m.st.have < q.cost) throw `This costs about ${arcs(q.cost)} ARCADE and your ARCADE address has ${arcs(m.st.have)}: send it a little more first.`;
    // A text is sent by the press of Send, its cost shown beside it; anything dearer is asked about.
    if (q.cost > 1e6 || q.txs > 4) {
      say('');
      if (!(await ask('Send this message?', `It goes out in ${q.txs} pieces and costs about ${arcs(q.cost)} ARCADE from your ARCADE address.`, 'Send')) || m !== M) return;
    }
    say('Signing and sending…', 'wait');
    const k = draftKey();
    const r = await mail('send', { to, text, file: m.file, group: m.open && m.open.group ? m.open.group : undefined });
    if (m !== M) return;
    const box = $(boxId());
    if (box) box.value = '';
    delete m.drafts[k];
    Object.assign(m, { file: null, quote: null, msg: '', busy: '' });
    const o = m.open || { peer: r.to.key };
    await openMail(o, !!m.open);
    m.msg = `Sent for ${arcs(r.cost)} ARCADE. They can read it once it's in a block, usually within a few minutes.`;
    m.tone = 'good';
    m.st = await mail('state');
    loadBalance('arctest', true);
  } catch (e) { if (m === M) { m.msg = String(e); m.tone = ''; } } finally { m.busy = ''; }
  if (m === M) renderSide();
}

/** Something done to a group (or a new one): what it costs is asked first, then it is sent. */
async function groupDo(what, args, title, text, ok, danger) {
  const m = M;
  if (m.busy) return;
  const say = (t, tone = '') => { m.msg = t; m.tone = tone; renderSide(); };
  const a = Object.assign({ what, id: m.open && m.open.group }, args);
  m.busy = what;
  say('Working out the cost…', 'wait');
  try {
    const q = await mail('group', a);
    if (m !== M) return;
    if (m.st && m.st.have != null && m.st.have < q.cost) throw `This costs about ${arcs(q.cost)} ARCADE and your ARCADE address has ${arcs(m.st.have)}: send it a little more first.`;
    say('');
    if (!(await ask(title, `${text}\n\nIt costs about ${arcs(q.cost)} ARCADE from your ARCADE address${q.txs > 1 ? ` (${q.txs} transactions)` : ''}.`, ok, danger)) || m !== M) return;
    say('Signing and sending…', 'wait');
    const r = await mail('group', Object.assign(a, { go: true }));
    if (m !== M) return;
    m.st = await mail('state');
    m.busy = '';
    m.pick = new Set();
    m.find = '';
    for (const id of ['g_name', 'g_desc', 'm_find']) if ($(id)) $(id).value = '';
    if (what === 'leave') { m.open = m.th = null; m.view = 'groups'; } else { m.view = 'groups'; await openMail({ group: what === 'create' || what === 'remove' ? r.id : a.id }); }
    m.msg = `Sent for ${arcs(r.cost)} ARCADE. The others see it once it's in a block.`;
    m.tone = 'good';
    loadBalance('arctest', true);
  } catch (e) { if (m === M) { m.msg = String(e); m.tone = ''; } } finally { m.busy = ''; }
  if (m === M) renderSide();
}

async function turnOn() {
  const m = M;
  m.busy = 'on'; m.msg = 'Working out the cost…'; m.tone = 'wait'; renderSide();
  try {
    const q = await mail('announce');
    m.msg = ''; renderSide();
    if (!(await ask('Turn on messages?', `This publishes your messaging key with your @name on the ARCADE chain, so people can seal messages for you. Only you can open them.\n\nIt costs about ${arcs(q.cost)} ARCADE from your ARCADE address.`, 'Turn on')) || m !== M) return;
    m.msg = 'Signing and sending…'; m.tone = 'wait'; renderSide();
    const r = await mail('announce', { go: true });
    m.st = await mail('state');
    m.msg = `Sent for ${arcs(r.cost)} ARCADE. People can message you once it's in a block.`; m.tone = 'good';
  } catch (e) { m.msg = String(e); m.tone = ''; } finally { m.busy = ''; }
  if (m === M) renderSide();
}

// ---------------------------------------------------------------- how it looks

function linked(t) {
  return String(t).split(/(https?:\/\/[^\s<>"'`]+)/).map((x, i) => (i % 2 ? `<a data-act="mlink" data-u="${esc(x)}">${esc(x)}</a>` : esc(x))).join('');
}

function messagesHtml() {
  const head = walletHead(false);
  if (!S.wallet.tag && !S.mesh.handle) return `${head}<div class="sec"><h4>Messages</h4><div class="muted">Private messages and groups with people on Arcade, sealed so only they can read them. They belong to your @name: claim one first.</div><button class="btn full" style="margin-top:10px" data-act="vwallet">Get your @name</button></div>`;
  if (M.open) return head + threadHtml();
  if (M.making) return head + makingHtml();
  const st = M.st;
  if (!st) return `${head}<div class="sec">${M.err ? `<div class="err">${esc(M.err)}</div><button class="btn grey" data-act="mload">Try again</button>` : '<div class="muted">Opening your messages…</div>'}</div>`;
  const tab = (k, n, c) => `<button data-act="mview" data-v="${k}" class="${M.view === k ? 'on' : ''}">${n}${c ? ` <b>${c}</b>` : ''}</button>`;
  const on = !st.ready || st.me.published ? '' : st.me.publishing ? '<div class="muted">Your messaging key is on its way: people can message you once it’s in a block.</div>'
    : `<div class="sec"><h4>Turn on messages</h4><div class="muted">People can't message you yet: your messaging key isn't published.</div><button class="btn full" data-act="mon" ${M.busy ? 'disabled' : ''}>Turn on messages</button></div>`;
  return `${head}
    <div class="row mnew"><button class="btn" data-act="mnew">New message</button><button class="btn grey" data-act="mgroup">New group</button></div>
    ${M.msg ? `<div class="err ${M.tone}">${esc(M.msg)}</div>` : ''}${on}
    <div class="ftabs four">${tab('chats', 'Chats', st.unread.chats)}${tab('groups', 'Groups', st.unread.groups)}${tab('requests', 'Requests', st.unread.requests)}${tab('contacts', 'Contacts')}</div>
    <div class="list">${listHtml(st)}</div>
    <div class="muted mfoot">${M.err ? `${esc(M.err)} ` : M.loading && !st.read ? 'Reading the sealed messages from the mesh: the first time takes a little while. ' : ''}Messages are opened on this computer with your 12 words: arcades only ever see them sealed. <a data-act="mwhole">Read all again</a></div>`;
}

const lastLine = (l) => (l ? (l.dir === 'out' ? 'You: ' : '') + (l.text || (l.file ? '📎 ' + l.file : '')) : '');
const chatRow = (c, more) => `<div class="it mrow${c.unread ? ' new' : ''}" data-act="mopen" data-peer="${esc(c.peer)}">${faceOf(c.who)}<span class="grow"><b>${esc(c.who.key === M.st.me.key ? 'Notes to yourself' : whoName(c.who))}</b><br><span class="muted">${esc(lastLine(c.last))}</span></span><span class="mside"><span class="muted">${esc(mwhen(c.last.at))}</span>${c.unread ? `<b class="mn">${c.unread}</b>` : ''}${more || ''}</span></div>`;

function listHtml(st) {
  if (M.view === 'groups') {
    return st.groups.map((g) => `<div class="it mrow${g.unread ? ' new' : ''}" data-act="mopen" data-group="${esc(g.id)}">${groupFace(g)}<span class="grow"><b>${esc(g.name)}</b><br><span class="muted">${esc(g.last ? lastLine(g.last) : `${g.members} member${g.members === 1 ? '' : 's'}`)}</span></span><span class="mside"><span class="muted">${esc(mwhen(g.last && g.last.at))}</span>${g.unread ? `<b class="mn">${g.unread}</b>` : ''}</span></div>`).join('')
      || '<div class="muted">No groups yet. Make one with New group, or ask someone to add you.</div>';
  }
  if (M.view === 'contacts') {
    return st.contacts.map((p) => `<div class="it mrow" ${p.key ? `data-act="mopen" data-peer="${esc(p.key)}"` : ''}>${faceOf(p)}<span class="grow"><b>${esc(whoName(p))}</b><br><span class="muted">${esc([p.tag && p.name, !p.key && 'hasn’t turned messages on yet'].filter(Boolean).join(' · '))}</span></span>${p.key ? '<span class="pill">Message</span>' : ''}</div>`).join('')
      || '<div class="muted">Everyone you follow shows here. <a data-act="vpeople">Find people to follow</a></div>';
  }
  if (M.view === 'requests') {
    return (st.requests.map((c) => chatRow(c)).join('') || '<div class="muted">Nothing here. Messages from people you don’t follow and haven’t written to wait here.</div>')
      + (st.muted.length ? `<h4 class="mh">Muted</h4>${st.muted.map((c) => chatRow(c, `<a data-act="munmute" data-k="${esc(c.peer)}">unmute</a>`)).join('')}` : '');
  }
  return st.chats.map((c) => chatRow(c)).join('') || `<div class="muted">${st.read || !M.loading ? 'No conversations yet. Start one with New message.' : 'Reading…'}</div>`;
}

const groupFace = (g) => { const p = g.picture || (g.v1 && g.v1.picture); return p ? `<img class="av" src="${esc(p)}" alt="">` : `<span class="av">${esc(String(g.name || '?').slice(0, 1).toUpperCase())}</span>`; };

/** People to pick from: those followed whose messages are on, filtered by what is typed. */
function pickHtml(many, not) {
  const v = matchPeople(M.find, M.st ? M.st.contacts : []).filter((p) => !not || !not.has(p.key));
  return `<div class="list mpick">${v.map((p) => `<div class="it mrow" ${p.key ? `data-act="${many ? 'mpick' : 'mto'}" data-k="${esc(p.tag ? '@' + p.tag : p.address)}"` : ''}>${faceOf(p)}<span class="grow"><b>${esc(whoName(p))}</b><br><span class="muted">${p.key ? esc(p.tag && p.name ? p.name : '') : 'hasn’t turned messages on yet'}</span></span>${many && p.key ? `<span class="tick${M.pick.has(p.tag ? '@' + p.tag : p.address) ? ' on' : ''}">✓</span>` : ''}</div>`).join('') || `<div class="muted">${M.find.trim() ? 'Nobody you follow by that name. Any @name works, not only people you follow.' : 'The people you follow show here.'}</div>`}</div>`;
}
const pickedHtml = () => (M.pick.size ? `<div class="chips">${[...M.pick].map((t) => `<button class="pill" data-act="mpick" data-k="${esc(t)}" title="Take out">${esc(t.length > 26 ? t.slice(0, 10) + '…' : t)} ✕</button>`).join('')}</div>` : '');
const addLine = () => `<div class="row"><input class="field" id="m_find" placeholder="An @name, or pick below" value="${esc(M.find)}" autocomplete="off" spellcheck="false"><button class="btn grey" data-act="maddname">Add</button></div>${pickedHtml()}`;

function makingHtml() {
  const back = '<span class="back" data-act="mback">← Messages</span>';
  const err = M.msg ? `<div class="err ${M.tone}">${esc(M.msg)}</div>` : '';
  if (M.making === 'group') {
    return `${back}<div class="sh"><h2>New group</h2></div><input class="field" id="g_name" placeholder="Group name" maxlength="60"><input class="field" id="g_desc" placeholder="Description (optional)" maxlength="200">
      <h4 class="mh">Who is in it</h4>${addLine()}${err}<button class="btn full" data-act="gcreate" ${M.busy ? 'disabled' : ''}>Create and invite${M.pick.size ? ` ${M.pick.size}` : ''}</button>${pickHtml(true)}
      <div class="muted">Each person gets the group's key in a private message, so only the group can read it. It works with everyone on Arcade V1 too.</div>`;
  }
  return `${back}<div class="sh"><h2>New message</h2></div><input class="field" id="m_to" placeholder="To: @name" value="${esc(M.find)}" autocomplete="off" spellcheck="false">${composeHtml()}${err}${pickHtml(false)}`;
}

function composeHtml() {
  return `<div class="mbox"><textarea class="field" id="${esc(boxId())}" placeholder="Write a message" rows="3"></textarea>
    ${M.file ? `<div class="muted">📎 ${esc(M.file.name)} · ${(M.file.size / 1024).toFixed(1)} KB <a data-act="mnofile">remove</a></div>` : ''}${M.fileMsg ? `<div class="err">${esc(M.fileMsg)}</div>` : ''}
    <div class="row"><label class="btn grey mclip" title="Send a picture or a file">📎<input type="file" id="m_file" hidden></label><span class="muted grow" id="m_cost">${esc(costLine())}</span><button class="btn" data-act="msend" title="Ctrl+Enter" ${M.busy ? 'disabled' : ''}>${M.busy === 'send' ? 'Sending…' : 'Send'}</button></div></div>`;
}

function fileHtml(m) {
  if (!m.file) return '';
  const pic = /^image\//.test(m.file.type || '') && m.file.size < 2e6;
  if (pic && !MPICS.has(m.id)) {
    MPICS.set(m.id, '');
    mail('picture', { id: m.id }).then((u) => { MPICS.set(m.id, u); renderSide(); }, () => {});
  }
  const u = pic && MPICS.get(m.id);
  return `<div class="mfile">${u ? `<img src="${esc(u)}" alt="">` : ''}<span class="muted">📎 ${esc(m.file.name)} · ${(m.file.size / 1024).toFixed(1)} KB · <a data-act="msave" data-k="${esc(m.id)}">Save</a></span></div>`;
}

function bubble(m, members, admin) {
  if (m.kind === 'group_added') return `<div class="mnote">${esc(m.text)}</div>`;
  const mine = m.dir !== 'in', by = members && members[m.by];
  return `<div class="mb ${mine ? 'mine' : ''}">${members && !mine ? `<div class="gold">${esc(by ? whoName(by) : String(m.from_address).slice(0, 10) + '…')}</div>` : ''}${m.text ? `<div class="mt">${linked(m.text)}</div>` : ''}${fileHtml(m)}
    <div class="mm">${esc(mwhen(m.at))}${m.height ? '' : ' · waiting for a block'}${admin && m.text ? ` · <a data-act="gpin" data-k="${esc(m.id)}">pin</a>` : ''}</div></div>`;
}

function threadHtml() {
  const back = '<span class="back" data-act="mback">← Messages</span>';
  const t = M.th;
  if (!t) return `${back}<div class="${M.msg ? 'err' : 'muted'}">${esc(M.msg || 'Opening…')}</div>`;
  const err = M.msg ? `<div class="err ${M.tone}">${esc(M.msg)}</div>` : '';
  const k = keyOf(M.open);
  if (M.open.peer) {
    const w = t.who, self = M.st && w.key === M.st.me.key;
    const req = !self && !w.contact && !t.messages.some((m) => m.dir === 'out');
    return `${back}<div class="it mhead">${faceOf(w)}<span class="grow"><b>${esc(self ? 'Notes to yourself' : whoName(w))}</b><br><span class="muted">${esc(w.tag && w.name ? w.name + ' · ' : '')}<span title="Their messaging key's fingerprint">${esc(w.fingerprint || '')}</span></span></span></div>
      <div class="macts">${w.address && !self ? `<a data-act="person" data-a="${esc(w.address)}">Their page</a>${w.contact ? '' : `<a data-act="mfollow" data-k="${esc(w.tag || w.address)}">Follow</a>`}<a data-act="${t.muted ? 'munmute' : 'mmute'}" data-k="${esc(M.open.peer)}">${t.muted ? 'Unmute' : 'Mute'}</a>` : ''}</div>
      ${req && t.messages.length ? '<div class="muted">Someone you don’t follow. Answer or follow them to move this to your Chats, or mute them.</div>' : ''}
      <div id="m_thread" data-k="${esc(k)}">${t.messages.map((m) => bubble(m)).join('') || '<div class="muted">No messages yet.</div>'}</div>${err}${composeHtml()}`;
  }
  const g = t.group, v1 = g.v1 || {}, pinned = v1.pinned && t.messages.find((m) => m.id === v1.pinned);
  const there = g.members.filter((m) => !m.left);
  const top = `${back}<div class="it mhead">${groupFace(g)}<span class="grow"><b>${esc(g.name)}</b><br><span class="muted">${esc(v1.description || '')}</span></span></div>
    <div class="macts"><a data-act="ginfo">${M.info ? 'Back to the chat' : `${there.length} member${there.length === 1 ? '' : 's'}${g.admin ? ' · edit' : ''}`}</a><a data-act="gadd">Add people</a><a data-act="gleave">Leave</a></div>`;
  if (M.making === 'add') return `${top}<h4 class="mh">Add people</h4>${addLine()}${err}<button class="btn full" data-act="gaddgo" ${M.busy ? 'disabled' : ''}>Add${M.pick.size ? ` ${M.pick.size}` : ''} to the group</button>${pickHtml(true, new Set(g.members.map((m) => m.key)))}`;
  if (M.info) {
    return `${top}${err}<div class="list">${g.members.map((m) => `<div class="it">${faceOf(m)}<span class="grow"><b>${esc(whoName(m))}${m.you ? ' (you)' : ''}</b><br><span class="muted">${m.creator ? 'made the group' : m.admin ? 'admin' : m.left ? 'left' : 'member'}</span></span>${g.admin && !m.you && !m.creator && !m.left ? `<span class="pst"><a data-act="gadmin" data-k="${esc(m.key)}">${m.admin ? 'not admin' : 'make admin'}</a><a data-act="gremove" data-k="${esc(m.key)}">take out</a></span>` : ''}</div>`).join('')}</div>
      ${g.admin ? `<div class="sec"><h4>Edit</h4><input class="field" id="g_edit_${esc(g.id)}" placeholder="Description" maxlength="200" value="${esc(v1.description || '')}"><div class="row"><button class="btn grey" data-act="gdesc">Save description</button><label class="btn grey">Picture<input type="file" id="m_gpic" accept="image/*" hidden></label></div></div>` : ''}`;
  }
  return `${top}${pinned ? `<div class="mpin">📌 ${esc(pinned.text)}</div>` : ''}<div id="m_thread" data-k="${esc(k)}">${t.messages.map((m) => bubble(m, g.members, g.admin)).join('') || '<div class="muted">No messages in this group yet.</div>'}</div>${err}${composeHtml()}`;
}

// ---------------------------------------------------------------- its buttons (app.js `act` hands them over)

const memberOf = (k) => (M.th && M.th.group ? M.th.group.members.find((m) => m.key === k) : null);
const leaveForm = () => { saveDraft(); Object.assign(M, { open: null, th: null, making: null, info: false, msg: '', find: '', file: null, fileMsg: '', quote: null, pick: new Set() }); $('sidebody').scrollTop = 0; };
const MACTS = {
  vmessages() { walletView.tab = 'messages'; walletView.row = null; $('sidebody').scrollTop = 0; renderSide(); if (walletView.addrs) loadMail(); },
  mload() { M.err = ''; renderSide(); loadMail(); },
  mwhole() { loadMail(true); renderSide(); },
  mon: turnOn,
  mview(d) { M.view = d.v; M.msg = ''; renderSide(); },
  mopen(d) { openMail(d.group ? { group: d.group } : { peer: d.peer }); },
  mback() { leaveForm(); renderSide(); loadMail(); },
  mnew() { leaveForm(); M.making = 'new'; renderSide(); if ($('m_to')) $('m_to').focus(); },
  mgroup() { leaveForm(); M.making = 'group'; renderSide(); if ($('g_name')) $('g_name').focus(); },
  mto(d) { M.find = d.k; if ($('m_to')) $('m_to').value = d.k; renderSide(); if ($(boxId())) $(boxId()).focus(); },
  mpick(d) { if (!M.pick.delete(d.k)) M.pick.add(d.k); renderSide(); },
  async maddname() {
    const m = M, n = (($('m_find') && $('m_find').value) || '').trim();
    if (!n) return;
    try { const p = await mail('who', { name: n }); if (m !== M) return; m.pick.add(p.tag ? '@' + p.tag : p.address); m.find = ''; m.msg = ''; if ($('m_find')) $('m_find').value = ''; } catch (e) { m.msg = String(e); m.tone = ''; }
    renderSide();
  },
  msend: sendMail,
  mnofile() { M.file = null; saveDraft(); renderSide(); quoteNow().then(showCost, () => {}); },
  mlink(d) { newTab(d.u, { mode: 'web2' }); },
  async msave(d) { try { toast('Saved to ' + (await mail('save', { id: d.k })) + '. Open files only from people you trust.', 6000); } catch (e) { toast(String(e)); } },
  async mmute(d) { M.st = await mail('mute', { key: d.k, on: true }); leaveForm(); M.msg = 'Muted. They are at the bottom of Requests.'; M.tone = 'good'; mailBadge(); renderSide(); },
  async munmute(d) { M.st = await mail('mute', { key: d.k, on: false }); if (M.th) M.th.muted = false; mailBadge(); renderSide(); },
  mfollow(d) { walletView.tab = 'people'; F.q = d.k; F.hits = null; renderSide(); loadPeople(); const f = $('f_find'); if (f) { f.value = d.k; f.dispatchEvent(new Event('input', { bubbles: true })); } },
  gcreate() {
    const name = ($('g_name').value || '').trim();
    const say = (t) => { M.msg = t; M.tone = ''; renderSide(); };
    if (!name) return say('Give the group a name.');
    if (!M.pick.size) return say('Pick at least one person.');
    return groupDo('create', { name, description: $('g_desc').value || '', members: [...M.pick] }, `Make the group “${name}”?`, `${M.pick.size} ${M.pick.size === 1 ? 'person is' : 'people are'} invited: ${[...M.pick].join(', ')}.`, 'Create and invite');
  },
  ginfo() { M.info = !M.info; M.making = null; M.msg = ''; renderSide(); },
  gadd() { saveDraft(); M.making = M.making === 'add' ? null : 'add'; M.info = false; M.pick = new Set(); M.find = ''; M.msg = ''; renderSide(); },
  gaddgo() { if (!M.pick.size) { M.msg = 'Pick at least one person.'; M.tone = ''; return renderSide(); } return groupDo('add', { members: [...M.pick] }, `Add ${[...M.pick].join(', ')}?`, 'They get the group’s key, and can read what was written before too.', 'Add'); },
  gleave() { return groupDo('leave', {}, `Leave “${M.th.group.name}”?`, 'The others are told you left.', 'Leave', true); },
  gpin(d) { return groupDo('update', { changes: { pinned: d.k } }, 'Pin this message?', 'Everyone in the group sees it at the top.', 'Pin'); },
  gdesc() { return groupDo('update', { changes: { description: $('g_edit_' + M.th.group.id).value } }, 'Change the description?', 'Everyone in the group sees it.', 'Change it'); },
  gadmin(d) {
    const g = M.th.group, p = memberOf(d.k), now = g.members.filter((m) => m.admin).map((m) => m.key);
    const admins = p.admin ? now.filter((k) => k !== d.k) : [...now, d.k];
    return groupDo('update', { changes: { admins } }, p.admin ? `Take admin from ${whoName(p)}?` : `Make ${whoName(p)} an admin?`, 'Admins can edit the group, pin messages and take people out.', 'Yes');
  },
  gremove(d) { return groupDo('remove', { keys: [d.k] }, `Take ${whoName(memberOf(d.k))} out of the group?`, 'Everyone else gets a new group key, so they can’t read what is written from now on.', 'Take them out', true); },
  sgo(d) { pickPerson(d.i, false); },
  sgh(d) { pickPage(d.i); },
  smsg(d) { pickPerson(d.i, true); },
};

// ---------------------------------------------------------------- Enter does what the button does

document.addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' || e.isComposing) return;
  const t = e.target;
  if (/^m_text_/.test(t.id)) { if (e.ctrlKey || e.metaKey) { e.preventDefault(); sendMail(); } return; }
  if (t.tagName !== 'INPUT') return;
  if (t.dataset.pw) { e.preventDefault(); return answerSheet(+t.dataset.pw, true); }
  if (t.id === 'w_pw' && $('w_pw2')) { e.preventDefault(); return $('w_pw2').focus(); }
  const does = { w_unlock: 'unlock', w_pw: 'import', w_pw2: 'create2', m_find: 'maddname' }[t.id];
  const b = does && document.querySelector(`#sidebody [data-act="${does}"]`);
  if (b && !b.disabled) { e.preventDefault(); b.click(); }
});

// ---------------------------------------------------------------- people suggested while typing an @name

S.people = [];
invoke('store_get', { name: 'people' }).then((v) => { if (Array.isArray(v) && !S.people.length) S.people = v; }).catch(() => {});
/** Who is followed, kept for the address bar (it works while the wallet is locked too; follows are public). */
function keepPeople(list) {
  const v = list.filter((p) => p.address).map((p) => ({ tag: p.tag || null, name: p.name || (p.profile && p.profile.n) || null, address: p.address, profile: p.profile && p.profile.p ? { p: p.profile.p } : null }));
  if (JSON.stringify(v) === JSON.stringify(S.people)) return;
  S.people = v;
  invoke('store_put', { name: 'people', value: v }).catch(() => {});
}
/** Those whose @name or name starts with what is typed, then those that have it inside. */
function matchPeople(q, list) {
  const s = String(q || '').trim().replace(/^@/, '').toLowerCase();
  const rank = (p) => { const v = [p.tag, p.name].filter(Boolean).map((x) => x.toLowerCase()); return !s || v.some((x) => x.startsWith(s)) ? 0 : v.some((x) => x.includes(s)) ? 1 : 2; };
  return list.map((p) => [rank(p), p]).filter((x) => x[0] < 2).sort((a, b) => a[0] - b[0] || String(a[1].tag || a[1].name || '').localeCompare(String(b[1].tag || b[1].name || ''))).map((x) => x[1]);
}

// ---------------------------------------------------------------- pages visited, while typing an address

/** The ways a visited page may be typed: "github.com/rust-lang/rust" (and its host), "doge/heimdall.doge" (and the
 *  name alone), a Web3 page as the address bar shows it. Lower case. */
function typedForms(url) {
  if (url.startsWith(W3)) {
    const s = shown(url).toLowerCase(), out = [s, s.replace(/^web3:\/\//, '')];
    const m = s.match(/^([a-z]+)\/([^/]+\.[^/]+)/);
    if (m) out.push(s.slice(m[1].length + 1), m[2]);
    return out;
  }
  try {
    const u = new URL(url);
    if (!/^https?:$/.test(u.protocol)) return [];
    const host = u.host.toLowerCase().replace(/^www\./, ''), rest = (u.pathname + u.search).replace(/\/$/, '');
    return [host + rest, host];
  } catch (e) { return []; }
}
/** Pages in History for what is typed: those whose address starts with it first, then those with it in their address
 *  or title; often and lately visited first. `best`: what the address bar may finish, the page and its typed form. */
function matchPages(q) {
  const s = q.trim().toLowerCase().replace(/^https?:\/\//, '').replace(/^www\./, '');
  if (!s || /\s{2}/.test(s)) return { list: [] };
  const seen = new Map();
  for (const h of S.history.slice(0, 5000)) {
    if (!h.url || isWelcome(h.url)) continue;
    const k = pageOf(h.url);
    const e = seen.get(k);
    if (e) { e.n++; continue; }
    seen.set(k, { url: k, title: h.title || '', at: h.at || 0, n: 1, forms: typedForms(k) });
  }
  const out = [];
  for (const e of seen.values()) {
    const f = e.forms.filter((x) => x.startsWith(s)).sort((a, b) => a.length - b.length)[0];
    if (f) { out.push({ ...e, rank: 0, form: f }); continue; }
    if (s.length >= 2 && (e.forms.some((x) => x.includes(s)) || e.title.toLowerCase().includes(s))) out.push({ ...e, rank: 1 });
  }
  // (Visits count for most; of pages visited as often, the latest; then the shorter address.)
  const score = (e) => e.n * 4 + Math.max(0, 30 - (Date.now() - e.at) / 864e5);
  out.sort((a, b) => a.rank - b.rank || Math.round(score(b)) - Math.round(score(a)) || b.at - a.at || (a.form || a.url).length - (b.form || b.url).length);
  const list = out.slice(0, 6);
  return { list, best: list[0] && list[0].rank === 0 ? list[0] : null };
}

let SUG = { list: [], pages: [], i: -1, box: null };
function suggest(box, anchor, ev) {
  // Only while typing in it: nothing comes up under a box that isn't being typed in.
  if (document.activeElement !== box || !box.value.trim()) { if (S.pop === 'suggest') closePop(); return; }
  const q = box.value.trim();
  // "@" and a name, or two letters of one alone: never an address or a search of several words.
  const want = /^@[\w]*$/.test(q) || /^[a-z0-9_]{2,24}$/i.test(q);
  const list = want ? matchPeople(q, S.people).slice(0, 8) : [];
  const typed = box.value, end = box.selectionStart === typed.length;
  const m = q.startsWith('@') ? { list: [] } : matchPages(typed);
  if (!list.length && !m.list.length) { SUG = { list: [], pages: [], i: -1, box }; if (S.pop === 'suggest') closePop(); return; }
  SUG = { list, pages: m.list, i: -1, box, anchor, inline: null };
  // The page been to most like this: on top, and on a computer its address is finished in the bar, the rest picked, so
  // Enter opens it and typing on replaces it. (Not as letters are taken away, nor on a phone, whose keyboard guesses.)
  if (m.best) {
    SUG.i = 0;
    const rest = m.best.form.slice(typed.trim().toLowerCase().replace(/^https?:\/\//, '').replace(/^www\./, '').length);
    if (!window.PHONE && end && rest && ev && /^insert/.test(ev.inputType || '') && !/^https?:\/\//i.test(typed.trim())) {
      box.value = typed + rest;
      box.setSelectionRange(typed.length, box.value.length);
      SUG.inline = { text: box.value, url: m.best.url };
    }
    if (window.PHONE) SUG.i = -1;
  }
  drawSuggest();
}
const pageIcon = (url) => url.startsWith(W3) ? coinImg(ARC.ofUrl(url) || 'doge') : `<span class="sdot"></span>`;
function drawSuggest() {
  const n = SUG.pages.length;
  const pages = n ? `<div class="lab">Visited</div>${SUG.pages.map((e, i) => `<div class="sug${i === SUG.i ? ' on' : ''}"><button data-act="sgh" data-i="${i}">${pageIcon(e.url)}<span><b>${esc(e.title || siteName(e.url))}</b><small>${esc(shown(e.url))}</small></span></button></div>`).join('')}` : '';
  const people = SUG.list.length ? `<div class="lab">People you follow</div>${SUG.list.map((p, i) => `<div class="sug${n + i === SUG.i ? ' on' : ''}"><button data-act="sgo" data-i="${i}">${faceOf(p)}<span><b>${esc(whoName(p))}</b>${p.tag && p.name ? `<small>${esc(p.name)}</small>` : ''}</span></button><button class="smsg" data-act="smsg" data-i="${i}" title="Message them">✉</button></div>`).join('')}` : '';
  const html = pages + people;
  if (S.pop && S.pop !== 'suggest') closePop();
  const el = $('suggest'), r = SUG.anchor.getBoundingClientRect();
  el.innerHTML = html;
  el.hidden = false;
  el.style.visibility = 'hidden'; // (drawn in the layer above the page, as the menus are)
  const w = Math.min(460, Math.max(280, r.width));
  Object.assign(el.style, { top: r.bottom + 4 + 'px', left: r.left + 'px', width: w + 'px' });
  S.pop = 'suggest';
  emit('pop-html', { html, cls: 'suggest', css: LOOK.css });
  invoke('pop_show', { x: r.left, y: r.bottom + 4, w, h: Math.min(el.offsetHeight, window.innerHeight - r.bottom - 12), typing: true, gen: popGen() }).catch(() => { el.style.visibility = ''; });
}
function pickPage(i) {
  const e = SUG.pages[+i];
  closePop();
  if (!e) return;
  if (SUG.box) SUG.box.blur();
  if (SUG.box && SUG.box.id === 'startq') SUG.box.value = '';
  go(e.url);
}
function pickPerson(i, message) {
  const p = SUG.list[+i];
  closePop();
  if (!p) return;
  if (SUG.box) { SUG.box.value = ''; SUG.box.blur(); }
  if (!message) { setMode('web3'); return go(`${W3}/_/address/arctest/${p.address}`); }
  walletView.tab = 'messages';
  walletView.row = null;
  if (S.side !== 'wallet') openSide('wallet'); else renderSide();
  if (!walletView.addrs) return toast('Unlock your wallet to message ' + whoName(p));
  leaveForm();
  M.making = 'new';
  M.find = p.tag ? '@' + p.tag : p.address;
  renderSide();
  if ($('m_to')) $('m_to').value = M.find;
  loadMail();
}
for (const [id, anchor] of [['url', 'addr'], ['startq', 'startform']]) {
  const box = $(id);
  box.addEventListener('input', (e) => suggest(box, $(anchor), e));
  box.addEventListener('blur', () => setTimeout(() => { if (S.pop === 'suggest' && document.activeElement !== box) closePop(); }, 300));
  box.addEventListener('keydown', (e) => {
    if (S.pop !== 'suggest') return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const n = SUG.pages.length + SUG.list.length;
      SUG.i = e.key === 'ArrowDown' ? (SUG.i + 1) % n : SUG.i <= 0 ? n - 1 : SUG.i - 1;
      // (The page picked is what the bar shows; the finished part is dropped.)
      if (SUG.inline) { box.value = SUG.inline.text.slice(0, box.selectionStart); SUG.inline = null; }
      drawSuggest();
    } else if (e.key === 'Enter') {
      // A page finished in the bar, or one picked with the arrows; not when the bar was changed since.
      const p = SUG.pages.length;
      if (SUG.i >= 0 && SUG.i < p && (!SUG.inline || box.value === SUG.inline.text)) { e.preventDefault(); e.stopPropagation(); pickPage(SUG.i); }
      else if (SUG.i >= p) { e.preventDefault(); e.stopPropagation(); pickPerson(SUG.i - p, false); } else closePop();
    }
  });
}
