// Every Arcade chain, and what typed text says about its chain: one list for the frame's address bar and chain menu, the
// Web3 pages and the welcome guide (served to pages as /_static/chains.js).
'use strict';
const ARC = (() => {
  // v: the first byte of its addresses (pay to a key, pay to a script); hrp: its bech32 prefix;
  // ix: the lists arcades on the mesh keep of it (Arcade V1's indexes, 17 December 2026): the explorer shows their tabs
  // whichever arcade is linked, as one that only borrows the chain names none;
  // t20: what its tokens are called (Arcade's tokens.rs `protocol`); also: other ways to type it.
  const CHAINS = [
    { key: 'doge', ix: 'addresses ord names maps tokens dunes collections dogefeed ledger', t20: 'DRC-20', name: 'Dogecoin', sym: 'Ð', v: [30, 22], also: ['dogecoin'] },
    { key: 'pep', ix: 'addresses ord names maps tokens collections ledger', t20: 'PRC-20', name: 'Pepecoin', sym: 'P', v: [56, 22], also: ['pepe', 'pepecoin'] },
    { key: 'arc', name: 'ARCADE', sym: 'A', v: [23, 28], also: ['arcade'] },
    { key: 'ltc', ix: 'addresses ledger', t20: 'LTC-20', name: 'Litecoin', sym: 'Ł', v: [48, 50], hrp: 'ltc', also: ['litecoin'] },
    { key: 'dgb', ix: 'addresses ord names maps tokens collections dogefeed ledger', t20: 'DGB-20', name: 'DigiByte', sym: 'D', v: [30, 63], hrp: 'dgb', also: ['digibyte', 'digi'] },
    { key: 'btc', name: 'Bitcoin', sym: '₿', v: [0, 5], hrp: 'bc', also: ['bitcoin'] },
    { key: 'bel', name: 'Bellscoin', sym: 'B', v: [25, 30], hrp: 'bel', also: ['bells', 'bellscoin'] },
    { key: 'lky', name: 'Luckycoin', sym: 'L', v: [47, 5], also: ['luckycoin'] },
    { key: 'jkc', name: 'Junkcoin', sym: 'J', v: [16, 5], hrp: 'jc', also: ['junkcoin'] },
    { key: 'shic', ix: 'ord', t20: 'SHC-20', name: 'Shibacoin', sym: 'S', v: [63, 22], also: ['shibacoin'] },
    { key: 'wjk', ix: 'addresses ord names maps tokens collections ledger', t20: 'WJK-20', name: 'Wojakcoin', sym: 'W', v: [73, 5], hrp: 'wj', also: ['wojakcoin', 'wojak'] },
    { key: 'kot', name: 'Kotia', sym: 'K', v: [46, 45], also: ['kotia'] },
    { key: 'flop', ix: 'addresses ord names maps ledger', name: 'Flopcoin', sym: 'F', v: [35, 22], also: ['flopcoin'] },
    { key: 'arctest', ix: 'addresses names ledger', name: 'ARCADE testnet', sym: 'a', test: true, v: [83, 87], also: ['arcadetest', 'tarc'] },
    { key: 'dogetest', t20: 'DRC-20', name: 'Dogecoin testnet', sym: 'ð', test: true, v: [113, 196], also: ['dogecointest', 'tdoge'] },
    { key: 'peptest', ix: 'addresses ord names maps tokens collections ledger', t20: 'PRC-20', name: 'Pepecoin testnet', sym: 'p', test: true, v: [113, 196], also: ['pepetest', 'pepecointest', 'tpep'] },
    { key: 'ltctest', t20: 'LTC-20', name: 'Litecoin testnet', sym: 'ł', test: true, v: [111, 58], hrp: 'tltc', also: ['litecointest', 'tltc'] },
    { key: 'dgbtest', ix: 'addresses ord names maps collections dogefeed ledger', name: 'DigiByte testnet', sym: 'd', test: true, v: [126, 140], hrp: 'dgbt', also: ['digibytetest', 'digitest', 'dgbt', 'tdgb'] },
    { key: 'btctest', name: 'Bitcoin testnet', sym: 'b', test: true, v: [111, 196], hrp: 'tb', also: ['bitcointest', 'tbtc'] },
  ];
  const of = (k) => CHAINS.find((c) => c.key === k);

  /** A name to type on chain `k`, as an example: a site that is there, else a made-up one ("ltc/yourname.ltc"). */
  const SITES = { doge: 'heimdall.doge', pep: 'ribbit.pepe' };
  const example = (k) => `${k}/${SITES[k] || 'yourname.' + k.replace(/test$/, '')}`;

  /** The chain a typed word names ("pep", "pepe", "Pepecoin", "dgb-testnet"): its key, or null. */
  function key(w) {
    const s = String(w || '').toLowerCase().replace(/[\s_-]/g, '').replace(/testnet$/, 'test');
    const c = CHAINS.find((x) => x.key === s || x.also.includes(s));
    return c ? c.key : null;
  }

  /** "pepe/ribbit.pepe" as {chain: 'pep', rest: 'ribbit.pepe'}; chain null without one. The last of several counts. */
  function split(q) {
    let chain = null, rest = String(q || '').trim().replace(/^\/+/, '');
    for (;;) {
      const m = rest.match(/^([a-z][a-z _-]{1,20})\/+(.+)$/i);
      const k = m && key(m[1]);
      if (!k) return { chain, rest };
      chain = k;
      rest = m[2].trim();
    }
  }

  const B58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz';
  /** The chains an address can be on, by how it is made (the same form can be several chains'). */
  function ofAddress(a) {
    a = String(a || '').trim();
    const b = a.toLowerCase().match(/^([a-z]{2,4})1[02-9ac-hj-np-z]{25,87}$/);
    if (b) return CHAINS.filter((c) => c.hrp === b[1]).map((c) => c.key);
    if (!/^[1-9A-HJ-NP-Za-km-z]{25,36}$/.test(a)) return [];
    let n = 0n;
    for (const ch of a) n = n * 58n + BigInt(B58.indexOf(ch));
    // 25 bytes: the version, 20 of a hash, 4 of a checksum. (A leading 1 is a zero byte.)
    if (n >= 1n << 200n || (n < 1n << 180n && a[0] !== '1')) return [];
    const v = Number(n >> 192n);
    return CHAINS.filter((c) => c.v.includes(v)).map((c) => c.key);
  }
  /** The chain of address `a`: `now` when it can be there, else the first it can be on; null for no address. */
  function addressChain(a, now) {
    const on = ofAddress(a);
    return on.includes(now) ? now : on[0] || null;
  }

  /** The chain a Web3 page's address names, or null. */
  function ofUrl(url) {
    let u;
    try { u = new URL(url, 'http://web3.localhost'); } catch (e) { return null; }
    const m = u.pathname.match(/^\/(?:site|app|_\/(?:address|tx|block|token|search|app))\/([a-z]+)\//);
    const k = m ? m[1] : u.searchParams.get('chain');
    return k && of(k) ? k : null;
  }
  return { CHAINS, of, example, key, split, ofAddress, addressChain, ofUrl };
})();
if (typeof module !== 'undefined') module.exports = ARC;
