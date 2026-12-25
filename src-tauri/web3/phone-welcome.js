// The phone app's welcome page: the steps tick themselves off.
'use strict';
const ui = (o) => fetch('http://arcadewallet.localhost/_ui', { method: 'POST', body: JSON.stringify(o) }).then((r) => r.json()).then((j) => j.result).catch(() => null);
document.addEventListener('click', (e) => { const b = e.target.closest('[data-do]'); if (b) ui({ do: b.dataset.do, url: b.dataset.url || '' }); });
async function look() {
  const s = await ui({ do: 'state' });
  if (!s) return;
  const done = (id, on) => document.getElementById(id).classList.toggle('done', !!on);
  const m = s.mesh || {}, on = m.state === 'linked';
  done('s-mesh', on);
  document.getElementById('mesh').textContent = on ? `Linked to an arcade${m.node_version ? ', version ' + m.node_version : ''}.` : m.state === 'offline' ? 'No arcade answers right now. It keeps trying by itself.' : 'Looking for an arcade… it happens by itself.';
  done('s-wallet', s.wallet && s.wallet.exists);
  done('s-tag', s.registered);
  done('s-web3', s.registered);
}
look();
setInterval(() => { if (!document.hidden) look(); }, 3000);
