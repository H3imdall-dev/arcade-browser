// The developer view: what is behind the page shown (its elements, console, requests, source and what it keeps), under it.
// To look only: there is nowhere to type code, as people are talked into pasting what robs them. Everything read here comes
// from the page, so all of it is written out with esc() and nothing of it is run in the frame.
'use strict';
const DEV = { on: false, tall: false, tab: 'con', label: null, open: new Set(), kids: {}, sel: null, info: null, pick: false, logs: [], log: 0, src: null, net: null, keep: null, view: null };
const DTABS = [['con', 'Console'], ['el', 'Elements'], ['net', 'Network'], ['src', 'Source'], ['sto', 'Storage']];
ICON.code = '<path d="M9 7l-5 5 5 5M15 7l5 5-5 5"/>';
ICON.target = '<circle cx="12" cy="12" r="7"/><path d="M12 2v5M12 17v5M2 12h5M17 12h5"/>';
const devTab = () => { const t = cur(); return t && t.label && !$('dev').hidden ? t.label : null; };
/** Runs one of this file's own scripts (a function's body) in the page; what it returns. */
async function inPage(code, label = devTab()) {
  if (!label) throw 'no page';
  const r = await invoke('phone_js', { tab: label, code: `(()=>{try{return{ok:(()=>{${code}\n})()}}catch(e){return{err:String(e)}}})()` });
  if (!r) throw 'the page did not answer';
  if (r.err) throw r.err;
  return r.ok;
}
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const DCUT = 300000;
/** The text at `url`, asked by the page itself. */
async function pageText(url) {
  const id = 'f' + Date.now(), label = devTab();
  await inPage(`const o=window.__arcadeDev=window.__arcadeDev||{};fetch(${JSON.stringify(url)}).then(r=>r.text()).then(t=>{o.${id}={t:t.slice(0,${DCUT}),n:t.length}},e=>{o.${id}={e:String(e)}})`, label);
  for (let i = 0; i < 60; i++) {
    await pause(250);
    const r = await inPage(`const o=window.__arcadeDev||{},r=o.${id};if(r)delete o.${id};return r||null`, label);
    if (r && r.e) throw r.e;
    if (r) return r;
  }
  throw 'it took too long';
}

// ---- elements: each is known by its place, the numbers to take from the document down to it

const AT = 'const at=p=>{let e=document;for(const i of p)e=e&&e.childNodes[i];return e};';
const BOX = '__arcade_box';
const steps = (key) => JSON.stringify(key ? key.split('.').map(Number) : []);
async function kidsOf(key) {
  const l = await inPage(`${AT}const e=at(${steps(key)});if(!e)return [];const out=[];
    e.childNodes.forEach((c,i)=>{const t=c.nodeType;if(c.id==='${BOX}')return;if(t===3){const x=c.data.trim();if(x)out.push({i,t,x:x.slice(0,2000)})}else if(t===8)out.push({i,t,x:c.data.slice(0,500)});else if(t===10)out.push({i,t,x:c.name});
    else if(t===1){const one=c.childNodes.length===1&&c.firstChild.nodeType===3&&c.firstChild.data.trim();out.push({i,t,n:c.localName,a:[...c.attributes].slice(0,40).map(a=>[a.name,a.value.slice(0,400)]),k:c.childNodes.length,x:one&&one.length<120?one:null})}});return out.slice(0,800)`);
  return (DEV.kids[key] = Array.isArray(l) ? l : []);
}
function treeHtml(key, deep) {
  return (DEV.kids[key] || []).map((c) => {
    const k = key ? key + '.' + (+c.i) : String(+c.i), pad = `style="padding-left:${Math.min(deep, 12) * 11 + 4}px"`;
    if (c.t !== 1) return `<div class="dn" ${pad}><i></i><span class="${c.t === 3 ? 'dx' : 'dc'}">${c.t === 8 ? '&lt;!--' : c.t === 10 ? '&lt;!doctype ' : ''}${esc(String(c.x))}${c.t === 8 ? '--&gt;' : c.t === 10 ? '&gt;' : ''}</span></div>`;
    const open = DEV.open.has(k), n = esc(String(c.n)), one = typeof c.x === 'string', more = +c.k > 0 && !one;
    const at = (Array.isArray(c.a) ? c.a : []).map(([a, v]) => ` <span class="da">${esc(String(a))}</span>${v === '' ? '' : `="<span class="dv">${esc(String(v))}</span>"`}`).join('');
    const end = `&lt;/<span class="dt">${n}</span>&gt;`;
    return `<div class="dn ${DEV.sel === k ? 'sel' : ''}" ${pad} data-dn="${k}"><i>${more ? (open ? '▾' : '▸') : ''}</i><span>&lt;<span class="dt">${n}</span>${at}&gt;${one ? `<span class="dx">${esc(c.x)}</span>` : more && !open ? '…' : ''}${open && more ? '' : end}</span></div>${open && more ? treeHtml(k, deep + 1) : ''}`;
  }).join('');
}
async function openTo(key) {
  const p = key.split('.');
  if (!DEV.kids['']) await kidsOf('');
  for (let i = 1; i < p.length; i++) { const k = p.slice(0, i).join('.'); DEV.open.add(k); if (!DEV.kids[k]) await kidsOf(k); }
}
async function choose(key) {
  DEV.sel = key;
  DEV.info = await inPage(`${AT}const e=at(${steps(key)});if(!e||!e.getBoundingClientRect)return null;const r=e.getBoundingClientRect(),s=getComputedStyle(e);
    let b=document.getElementById('${BOX}');if(!b){b=document.createElement('div');b.id='${BOX}';document.documentElement.append(b)}
    b.style.cssText='all:initial;position:fixed;pointer-events:none;z-index:2147483647;background:rgba(74,144,255,.28);outline:2px solid #4a90ff;left:'+r.left+'px;top:'+r.top+'px;width:'+r.width+'px;height:'+r.height+'px';
    return {w:Math.round(r.width),h:Math.round(r.height),s:['display','position','color','background-color','background-image','font-family','font-size','font-weight','line-height','margin','padding','border','border-radius','flex','grid-template-columns','gap','overflow','opacity','z-index','transform'].map(k=>[k,s.getPropertyValue(k)]).filter(x=>x[1]&&!['none','normal','auto','0px','static','visible'].includes(x[1])).map(x=>[x[0],x[1].slice(0,200)]),html:e.outerHTML.slice(0,200000)}`);
}
const unbox = (label) => inPage(`const b=document.getElementById('${BOX}');if(b)b.remove();const o=window.__arcadeDev;if(o&&o.off)o.off()`, label).catch(() => {});
/** The next touch on the page picks what is under it. */
async function pickOne() {
  DEV.pick = !DEV.pick;
  const label = devTab();
  if (!DEV.pick) { await unbox(label); return dev(); }
  await inPage(`const o=window.__arcadeDev=window.__arcadeDev||{};if(o.off)o.off();o.got=null;const stop=e=>{e.preventDefault();e.stopImmediatePropagation()},
    hit=e=>{stop(e);let n=e.composedPath().find(x=>x.nodeType===1&&x.getRootNode()===document)||e.target;const p=[];while(n&&n!==document){p.unshift([].indexOf.call(n.parentNode.childNodes,n));n=n.parentNode}o.got=p.join('.');o.off()},
    all=['pointerdown','pointerup','mousedown','mouseup'];all.forEach(k=>addEventListener(k,stop,true));addEventListener('click',hit,true);
    o.off=()=>{all.forEach(k=>removeEventListener(k,stop,true));removeEventListener('click',hit,true);o.off=null}`, label);
  dev();
  while (DEV.pick && devTab() === label && DEV.tab === 'el') {
    await pause(250);
    const k = await inPage('const o=window.__arcadeDev;return o&&o.got||null', label).catch(() => null);
    if (typeof k !== 'string' || !/^\d+(\.\d+)*$/.test(k)) continue;
    DEV.pick = false;
    DEV.kids = {}; DEV.open.clear();
    await openTo(k); await choose(k);
    dev();
    const s = document.querySelector('.dn.sel');
    if (s) s.scrollIntoView({ block: 'center' });
    return;
  }
  DEV.pick = false;
  unbox(label);
}

// ---- console: what the page wrote to it, and its errors

async function readLogs() {
  const label = devTab(), r = label && await invoke('phone_logs', { tab: label, from: DEV.log }).catch(() => null);
  if (!r || label !== devTab()) return false;
  // (Fewer lines than were read: the page was opened again.)
  if (r.to < DEV.log) { DEV.log = 0; DEV.logs = []; await readLogs(); return true; }
  DEV.log = r.to;
  DEV.logs.push(...r.list);
  if (DEV.logs.length > 500) DEV.logs.splice(0, DEV.logs.length - 500);
  return r.list.length > 0;
}
setInterval(async () => { if (DEV.tab === 'con' && devTab() && !S.side && await readLogs()) dev(true); }, 800);

// ---- the rest

const dsize = (n) => !(n > 0) ? '' : n < 1024 ? n + ' B' : n < 1048576 ? (n / 1024).toFixed(1) + ' kB' : (n / 1048576).toFixed(1) + ' MB';
const DREAD = {
  async el() {
    if (DEV.kids['']) return;
    const html = (await kidsOf('')).find((c) => c.n === 'html');
    if (!html) return;
    const k = String(+html.i);
    DEV.open.add(k);
    const b = (await kidsOf(k)).find((c) => c.n === 'body');
    if (b) { DEV.open.add(k + '.' + (+b.i)); await kidsOf(k + '.' + (+b.i)); }
  },
  con: readLogs,
  async net() { DEV.net = await inPage(`return performance.getEntriesByType('navigation').concat(performance.getEntriesByType('resource')).slice(0,600).map(e=>({u:e.name.slice(0,4000),k:e.entryType==='navigation'?'page':e.initiatorType,s:e.responseStatus||0,b:e.transferSize||e.encodedBodySize||0,c:!e.transferSize&&e.encodedBodySize>0,d:Math.round(e.duration)}))`); },
  async src() {
    if (DEV.src) return;
    const url = await inPage('return location.href');
    let s;
    try { s = Object.assign(await pageText(url), { how: 'As the site sent it' }); } catch (e) { s = Object.assign(await inPage(`const t=document.documentElement.outerHTML;return{t:t.slice(0,${DCUT}),n:t.length}`), { how: 'As the page is now' }); }
    DEV.src = s;
  },
  async sto() {
    DEV.keep = await inPage(`const all=s=>{try{return Object.keys(s()).slice(0,300).map(k=>[k.slice(0,300),String(s().getItem(k)).slice(0,1000)])}catch(e){return []}};let c='';try{c=document.cookie}catch(e){}return{Cookies:c.split('; ').filter(Boolean).map(c=>{const i=c.indexOf('=');return[c.slice(0,i),c.slice(i+1,i+1001)]}),'Local storage':all(()=>localStorage),'Session storage':all(()=>sessionStorage)}`);
  },
};
/** HTML or code with its parts coloured. */
function paint(t) {
  let out = '', last = 0;
  for (const m of t.matchAll(/(<!--[\s\S]*?-->)|(<\/?)([a-zA-Z][\w:-]*)|("[^"\n]{0,2000}")/g)) {
    out += esc(t.slice(last, m.index)) + (m[1] ? `<span class="dc">${esc(m[1])}</span>` : m[3] ? `${esc(m[2])}<span class="dt">${esc(m[3])}</span>` : `<span class="dv">${esc(m[4])}</span>`);
    last = m.index + m[0].length;
  }
  return out + esc(t.slice(last));
}
const DBODY = {
  el: () => `<div class="dbar"><button data-d="pick" class="${DEV.pick ? 'on' : ''}">${ic('target')}${DEV.pick ? 'Tap something on the page…' : 'Pick on the page'}</button><button data-d="again">${ic('reload')}Read again</button></div>${DEV.info ? `<div class="dinfo"><b>${esc(String(DEV.info.w))} × ${esc(String(DEV.info.h))}</b><button data-d="copyel">Copy its HTML</button>${(DEV.info.s || []).map(([k, v]) => `<div><span class="da">${esc(String(k))}</span>: ${esc(String(v))}</div>`).join('')}</div>` : ''}${treeHtml('', 0)}`,
  con: () => (DEV.logs.length ? `<div class="dbar"><button data-d="clear">Clear</button><button data-d="copylog">Copy</button><span class="muted">${DEV.logs.filter((l) => l.l === 'ERROR').length} errors</span></div>` : '') + (DEV.logs.map((l) => `<div class="dl ${{ ERROR: 'bad', WARNING: 'warn' }[l.l] || ''}">${esc(String(l.t))}${l.s ? `<em>${esc(String(l.s))}</em>` : ''}</div>`).join('') || '<div class="dnone">No errors or messages so far. What this page writes shows here as it happens; reload it to see it from the start.</div>'),
  net: () => `<div class="dbar"><button data-d="again">${ic('reload')}Read again</button><span class="muted">${(DEV.net || []).length} requests</span></div>${(DEV.net || []).map((e, i) => `<button class="dq ${+e.s >= 400 ? 'bad' : ''}" data-d="net" data-i="${i}"><span class="u">${esc(String(e.u).replace(/^https?:\/\//, ''))}</span><em>${[+e.s || '', esc(String(e.k)), e.c ? 'kept copy' : dsize(+e.b), (+e.d || 0) + ' ms'].filter(Boolean).join(' · ')}</em></button>`).join('')}`,
  src: () => !DEV.src ? '<div class="dnone">Reading…</div>' : `<div class="dbar"><button data-d="copysrc">Copy</button><span class="muted">${esc(DEV.src.how)} · ${dsize(+DEV.src.n)}${+DEV.src.n > DCUT ? ` (the first ${dsize(DCUT)} shown)` : ''}</span></div><pre>${paint(String(DEV.src.t))}</pre>`,
  sto: () => Object.entries(DEV.keep || {}).map(([n, l]) => `<h4>${esc(n)} (${l.length})</h4>${l.map(([k, v]) => `<div class="dl"><span class="da">${esc(String(k))}</span> ${esc(String(v))}</div>`).join('')}`).join('') + '<div class="dnone">These can keep you signed in: don’t show or send them to anyone. Cookies a site hides from its own scripts aren’t listed.</div>',
};
/** Draws the view; `end`: shows the newest line. */
function dev(end) {
  if ($('dev').hidden) return;
  $('devtabs').innerHTML = DTABS.map(([k, n]) => `<button data-d="tab" data-k="${k}" class="${DEV.tab === k ? 'on' : ''}">${n}</button>`).join('');
  $('devtall').innerHTML = ic(DEV.tall ? 'down' : 'up');
  const b = $('devbody'), v = DEV.view, at = b.scrollTop, low = at + b.clientHeight > b.scrollHeight - 60;
  b.innerHTML = v ? `<div class="dbar"><button data-d="vback">${ic('back')}Back</button><button data-d="vcopy">Copy address</button><button data-d="vtab">Open in a tab</button></div><div class="dl">${esc(v.u)}</div>${v.t === undefined ? '<div class="dnone">Reading…</div>' : v.err ? `<div class="dnone">${esc(v.t)}</div>` : `<pre>${paint(v.t)}</pre>`}` : DBODY[DEV.tab]();
  b.scrollTop = end && low ? b.scrollHeight : at;
}
async function readDev() {
  const k = DEV.tab;
  dev();
  try { await DREAD[k](); if (k === DEV.tab) dev(k === 'con'); } catch (e) { if (k === DEV.tab && !DEV.view) $('devbody').innerHTML = `<div class="dnone">This page can’t be read: ${esc(String(e))}</div>`; }
}
function freshDev() { Object.assign(DEV, { open: new Set(), kids: {}, sel: null, info: null, pick: false, src: null, net: null, keep: null, view: null }); }
function showDev() {
  const t = cur(), on = DEV.on && !!(t && t.label);
  if ($('dev').hidden !== !on) $('dev').hidden = !on;
  $('dev').classList.toggle('tall', DEV.tall);
  if (on && DEV.label !== t.label) { DEV.label = t.label; DEV.logs = []; DEV.log = 0; freshDev(); invoke('phone_dev', { tab: t.label }).catch(() => {}); readDev(); }
}
const phoneRender = render;
render = function () { showDev(); phoneRender(); };
PMENU.dev = () => { if (DEV.on) closeDev(); else { DEV.on = true; DEV.label = null; render(); } };
function closeDev() { const l = DEV.label; DEV.on = DEV.pick = false; DEV.label = null; if (l) unbox(l); render(); }
// Another page in the tab: what was read of the last one goes.
listen('tab-load', ({ payload: p }) => {
  if (!DEV.on || p.tab !== DEV.label) return;
  if (p.loading) { freshDev(); dev(); } else if (!DEV.view && DEV.tab !== 'con' && !(DEV.tab === 'el' && DEV.kids[''])) readDev();
});

$('devclose').innerHTML = ic('x');
$('devclose').onclick = closeDev;
$('devtall').onclick = () => { DEV.tall = !DEV.tall; showDev(); dev(); layout(); };
$('dev').addEventListener('click', async (e) => {
  const n = e.target.closest('[data-dn]'), b = e.target.closest('[data-d]');
  const copy = (t) => navigator.clipboard.writeText(t).then(() => toast('Copied'));
  try {
    if (n) {
      const k = n.dataset.dn;
      if (DEV.open.has(k) && (DEV.sel === k || e.target.tagName === 'I')) DEV.open.delete(k); else { DEV.open.add(k); await kidsOf(k); }
      await choose(k);
      return dev();
    }
    if (!b) return;
    switch (b.dataset.d) {
      case 'tab': DEV.tab = b.dataset.k; DEV.view = null; $('devbody').scrollTop = 0; return readDev();
      case 'pick': return await pickOne();
      case 'again': unbox(devTab()); freshDev(); return readDev();
      case 'clear': DEV.logs = []; return dev();
      case 'copylog': return copy(DEV.logs.map((l) => `${l.l}: ${l.t}${l.s ? ' (' + l.s + ')' : ''}`).join('\n'));
      case 'copyel': return DEV.info && copy(String(DEV.info.html));
      case 'copysrc': return DEV.src && copy(String(DEV.src.t));
      case 'vback': DEV.view = null; return dev();
      case 'vcopy': return copy(DEV.view.u);
      case 'vtab': { const u = DEV.view.u, t = cur(); if (/^https?:/.test(u)) newTab(u, { priv: t && t.priv }); return; }
      case 'net': {
        const v = DEV.view = { u: String(DEV.net[+b.dataset.i].u) };
        $('devbody').scrollTop = 0;
        dev();
        if (/\.(png|jpe?g|gif|webp|avif|ico|woff2?|ttf|mp[34]|webm|wasm)(\?|$)/i.test(v.u)) Object.assign(v, { t: 'This is a picture, font or film, not text. Open it in a tab to see it.', err: 1 });
        else try { v.t = String((await pageText(v.u)).t); } catch (x) { v.t = 'Its site doesn’t let this page read it. Open it in a tab instead.'; v.err = 1; }
        if (DEV.view === v) dev();
      }
    }
  } catch (x) { toast('This page can’t be read: ' + x); }
});
