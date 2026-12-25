// Shown in place of every Web3 page until this browser's user has a registered @name: what to do to get one, ticked off
// as it's done, and the page asked for once it's ready.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const ui = (what) => fetch('http://arcadewallet.localhost/_ui', { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify({ do: what }) })
    .then((r) => r.json()).then((j) => { if (j.error) throw new Error(j.error); return j.result; });
  $('open').addEventListener('click', () => ui('wallet').catch((e) => { $('state').textContent = String(e.message || e); }));
  const done = (id, yes) => $(id).classList.toggle('done', !!yes);

  async function look() {
    try {
      const s = await ui('state'), w = s.wallet || {}, m = s.mesh || {};
      if (s.registered) { location.reload(); return; }
      done('j-wallet', w.exists);
      // A claim sent has been paid for; before that, the wallet itself shows the balance.
      done('j-coins', w.claimed);
      $('state').textContent = m.state !== 'linked' ? 'Connecting to the mesh…'
        : !w.exists ? ''
        : w.tag ? '@' + w.tag + ': ' + (m.handle_why || 'checking on the mesh…')
        : w.locked ? 'Your wallet is locked: unlock it to go on.' : '';
    } catch (e) { /* asked again below */ }
    setTimeout(look, 2500);
  }
  look();
})();
