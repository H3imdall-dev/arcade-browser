// window.arcade: the Arcade wallet for any website open in the Arcade Browser.
// Sites can only ask; every connect, signature and payment is shown to the user in the wallet sidebar first.
(function () {
  if (window.arcade || window.top !== window) return;
  var base = 'http://arcadewallet.localhost/';
  // This tab's wallet key: put in by the browser, kept here in the top frame only. A frame inside the page never has
  // it, so it can't use the wallet as the page (security review AB-05). The page's own fetch, taken before the page runs.
  var KEY = '__ARCADE_TAB_KEY__', wfetch = window.fetch.bind(window);
  function to(method) { return base + method + '?t=' + KEY; }
  function call(method, params) {
    return wfetch(to(method), { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify(params || {}) })
      .then(function (r) { return r.json(); })
      .then(function (j) {
        if (j && j.error) { var e = new Error(j.error); e.code = j.code; if (j.reason) e.reason = j.reason; throw e; }
        return j ? j.result : null;
      });
  }
  function opts(o) { return typeof o === 'string' ? { chain: o } : (o || {}); }
  function withChain(k, o) { var p = {}; for (var x in (o || {})) p[x] = o[x]; p.chain = k; return p; }
  // Every chain the Arcade wallet has. arcade.doge, arcade.pep, ...: the same calls with the chain already named.
  var CHAINS = ['arc', 'doge', 'pep', 'ltc', 'dgb', 'btc', 'bel', 'lky', 'jkc', 'shic', 'wjk', 'kot', 'flop', 'arctest', 'dogetest', 'peptest', 'ltctest', 'dgbtest', 'btctest'];
  function chainApi(k) {
    return Object.freeze({
      chain: k,
      /** -> {chain, address, tag}: asks once per site and chain */
      connect: function () { return call('connect', { chain: k }); },
      /** -> the address, or null when the site isn't connected or the wallet is locked. Never asks. */
      getAddress: function () { return call('address', { chain: k, quiet: true }); },
      getBalance: function () { return call('balance', { chain: k }); },
      /** -> {inscriptions, names, tokens, dunes, balance, ...} */
      getHoldings: function (o) { return call('holdings', withChain(k, o)); },
      /** -> the signature (base64, Core's signmessage) */
      signMessage: function (message) { return call('signMessage', { chain: k, message: String(message) }).then(function (r) { return r.signature; }); },
      /** {to, amount: "1.5"} or {outputs: [{to | address, amount} | {data: "hex"}]} -> {txid, fee} */
      sendTransaction: function (o) { return call('send', withChain(k, o)); },
      signTransaction: function (o) { return call('signTransaction', withChain(k, o)); },
      broadcast: function (hex) { return call('broadcast', { chain: k, hex: typeof hex === 'string' ? hex : (hex && hex.hex) }); },
      /** {psbtHex, signInputs: [0], sighashTypes: [1], autoFinalized} -> {signedPsbtHex, signedPsbtBase64, txHex?} */
      signPsbt: function (o) { return call('signPsbt', withChain(k, typeof o === 'string' ? { psbtHex: o } : o)); },
      /** {psbts: [{psbtHex, signInputs, sighashTypes}]} -> {signedPsbts: [{signedPsbtHex, ...}]}: one sheet for all */
      signPsbts: function (o) { return call('signPsbts', withChain(k, Array.isArray(o) ? { psbts: o } : o)); },
      /** {each: "5", day: "50"}: asks the user to let payments up to `each` (fee included) through without a sheet */
      requestAutoApprove: function (o) { return call('autoApprove', withChain(k, o)); },
      getAutoApprove: function () { return call('autoApproveState', { chain: k }); },
      /** A game's save, to the player's own wallet: {contentType: 'application/json' | 'text/plain', data, encoding?: 'utf8' | 'base64', meta?: {title}}
       *  -> {inscriptionId, commitTxid, revealTxid, owner, size, feeKoinu, status}. A sheet every time. */
      inscribe: function (o) { return call('inscribe', withChain(k, o)); },
      /** Reads, no sheet. {page, per, search} -> {address, total, page, per, complete, items: [{claim, n, id, number}]} (connected sites) */
      getMaps: function (o) { return call('getMaps', withChain(k, o)); },
      /** Dogecoin. {} -> {address, coins: [{coin: "txid:vout", value, amount}], checked, most: 25, least}: the wallet's coins that
       *  may be split (in a block, holding no inscription or token), biggest first (a connected site) */
      getCoins: function (o) { return call('getCoins', withChain(k, o)); },
      /** Dogecoin. {coin: "txid:vout", n} or {coins: ["txid:vout", …] (1 to 20, from getCoins, joined), n: 2 to 25}
       *  -> {txid, n, each, fee, inputs}: split into n about equal coins, all to the wallet's own address, the network fee
       *  out of them. A sheet every time. Spendable once in a block. */
      splitCoin: function (o) { return call('splitCoin', withChain(k, o)); },
      /** {p, tag, since?, map?, address?, slot?, item?, page, per, random?} -> {total, complete, on, items: [{map?, n?, slot?, item?, owner, owner_tag, maker, carried, save_id, rev, height, time}]} */
      findSaves: function (o) { return call('findSaves', withChain(k, o)); },
      // HDPlay games' items (docs/HDPLAY.md; Dogecoin; a browser user with an @name). Each call takes the game's tag
      // (required: there is no default game). Reads, no sheet:
      /** {tag?} -> the game: {tag, name, owner, fee_bps, fee_min, pay_to, saves, series, test, lapses_at, ...} */
      getGame: function (o) { return call('getGame', withChain(k, o)); },
      /** {tag?, address?} -> {address, tag, realFrom, items: [item]} */
      getItems: function (o) { return call('getItems', withChain(k, o)); },
      /** {tag?, item} -> {id, status (sealed|for_sale|mint_offer|opened|owes_fee|inactive), canOpen, canList, kind, tier, n, name,
       *  holder, test, counts, opened, open, roll, listing, feeUnpaid, feeOwed, feeTo, soldFor, mint, minted} */
      getItem: function (o) { return call('getItem', withChain(k, typeof o === 'string' ? { item: o } : o)); },
      /** {tag?, map} -> {map, n, id, holder, world: {save_id, rev, owner, madeBy, carried, ...}, listing: {listingId, price, fee, seller,
       *  save_id, rev, builtBy, ...} | null, canList, feeUnpaid, feeOwed, feeTo, soldFor}: a Dogemap with its world */
      getMap: function (o) { return call('getMap', withChain(k, typeof o === 'string' ? { map: o } : o)); },
      /** {tag?, page?, per?} -> {tag, total, page, per, items: [item or map]}: what owes a market fee */
      getUnpaidFees: function (o) { return call('getUnpaidFees', withChain(k, o)); },
      /** {item} -> {receipt, by, map, height, hash, time, mapOk, seed, roll} | null */
      getOpen: function (o) { return call('getOpen', withChain(k, o)); },
      /** {address?} -> {address, items: [item]}: the items this address opened */
      getOpened: function (o) { return call('getOpened', withChain(k, o)); },
      /** {kind?, tier?, opened?, roll?, seller?, sort? (low|high|new), page?, per?} -> {total, page, per, items: [item with price, fee, seller, listingId]}
       *  {maps: true, seller?, sort?, page?, per?} -> {total, page, per, items: [map (getMap) with its listing]}: worlds for sale */
      getListings: function (o) { return call('getListings', withChain(k, o)); },
      /** {item} | {map} -> {listingId, price, fee, to, seller, height, pay, psbt} | null */
      getListing: function (o) { return call('getListing', withChain(k, o)); },
      /** {item} | {address} | {all: true}, each with paid? (true/false) -> [{item, buyer, seller, price, fee, paid, h, txid}] */
      getSales: function (o) { return call('getSales', withChain(k, o)); },
      // Each shown on a sheet first:
      /** {item, price, fee?} (koinu; fee defaults to the game's least) -> {psbt}: the seller's signed offer, not sent.
       *  {map, price, fee?} -> {psbt, save}: a world for sale; the list op names this save */
      signListing: function (o) { return call('signListing', withChain(k, o)); },
      /** -> {open, test, to, tiers: [{kind, tier, price, left, total}]} */
      getMint: function (o) { return call('getMint', withChain(k, o)); },
      /** {kind, tier} -> {id, n, kind, tier, price, psbt, coin}: a free item at random (nothing is held: the first mint in the mempool wins); error reason SOLD_OUT */
      pickMint: function (o) { return call('pickMint', withChain(k, o)); },
      /** {item, psbt?} -> {txid, txids, item}: shown on a sheet first; error reasons ALREADY_MINTED (mint another), NO_FUNDS, USER_REJECTED */
      mintItem: function (o) { return call('mintItem', withChain(k, o)); },
      /** {item, listing?} | {map, listing?} -> {txid, txids} */
      buyListing: function (o) { return call('buyListing', withChain(k, o)); },
      /** {inscription, to?} | {map, to?} -> {txid}: to this wallet's own address when `to` is left out (Delist) */
      sendInscription: function (o) { return call('sendInscription', withChain(k, o)); },
      /** {item} | {map} -> {txid}: it goes to this wallet's own address with its owed market fee to feeTo, in one transaction */
      payItemFee: function (o) { return call('payItemFee', withChain(k, o)); },
      /** read('explorer.map' | 'explorer.block' | 'explorer.inscription', args) -> what the arcade answers */
      read: function (cmd, args) { return call('read', { chain: k, cmd: String(cmd), args: args || {} }); }
    });
  }
  var api = {
    isArcade: true,
    version: '2',
    chains: CHAINS.slice(),
    /** Ask to connect: {chain: "doge"} -> {chain, address, tag} */
    connect: function (o) { return call('connect', opts(o)); },
    getAddress: function (o) { return call('address', opts(o)); },
    getBalance: function (o) { return call('balance', opts(o)); },
    /** {chains: ["doge", "pep"]} (or nothing: every connected chain) -> {doge: {...}, pep: {...} | {error}} */
    getBalances: function (o) { return call('balances', Array.isArray(o) ? { chains: o } : (o || {})); },
    getHoldings: function (o) { return call('holdings', opts(o)); },
    getChains: function () { return call('chains'); },
    /** signMessage("text", {chain}) -> {chain, address, signature} (Core's signmessage, base64) */
    signMessage: function (message, o) { var p = opts(o); p.message = String(message); return call('signMessage', p); },
    /** {chain, to, amount: "1.5"} or {chain, outputs: [{to, amount} | {data: "hex"}]} -> {txid, fee} */
    sendPayment: function (o) { return call('send', o || {}); },
    sendTransaction: function (o) { return call('send', o || {}); },
    /** As sendPayment, but signed only and handed back, not sent: -> {chain, hex, txid, fee} */
    signTransaction: function (o) { return call('signTransaction', o || {}); },
    /** {chain, hex} -> {chain, txid}: a signed transaction sent through the mesh to an arcade keeping that chain */
    broadcast: function (o) { return call('broadcast', o || {}); },
    signPsbt: function (o) { return call('signPsbt', o || {}); },
    signPsbts: function (o) { return call('signPsbts', o || {}); },
    requestAutoApprove: function (o) { return call('autoApprove', o || {}); },
    getAutoApprove: function (o) { return call('autoApproveState', opts(o)); },
    disconnect: function () { return call('disconnect'); },
    /** on("locked" | "disconnect", fn) */
    on: function (ev, fn) { if (ev === 'disconnect') ev = 'disconnected'; window.addEventListener('arcade:' + ev, function (e) { fn(e.detail); }); }
  };
  // arcade.realtime: rooms for on-chain games, the same calls as Arcade's /r/realtime.js (rooms.rs). The browser says
  // which game a page plays (the name it was opened through) and who the player is; join() never rejects: a room it
  // can't join comes back offline, with why. A room joined with {fast: true} also has the fast lane: the arcades
  // carry it (state 'direct'), and players they can't reach that way get it through the room, about three a second
  // (state 'room'), as Arcade's own window does.
  function makeRealtime() {
    var pid = (function () { var a = new Uint8Array(8); crypto.getRandomValues(a); return Array.prototype.map.call(a, function (b) { return ('0' + b.toString(16)).slice(-2); }).join(''); })();
    var rooms = {};   // page's room name -> Room
    var bySeat = {};  // seat -> Room
    var polling = false;
    var RTC = '\u001farcade-rtc:', FAST_MAX = 16384, FAST_TO_MAX = 64, RTC_PIECE = 300, LANE_WAIT = 5000, LANES_EVERY = 2000;
    function rt(m, p) { p = p || {}; p.pid = pid; return call(m, p); }
    function b64(buf) { var u = new Uint8Array(buf), t = ''; for (var i = 0; i < u.length; i++) t += String.fromCharCode(u[i]); return btoa(t); }
    function unb64(s) { var t = atob(s), u = new Uint8Array(t.length); for (var i = 0; i < t.length; i++) u[i] = t.charCodeAt(i); return u.buffer; }
    function emit(list, a, b, c) { (list || []).forEach(function (fn) { try { fn(a, b, c); } catch (err) { setTimeout(function () { throw err; }); } }); }

    function Room(name, opts, said) {
      this.name = name;
      this._opts = opts;
      this._on = { message: [], join: [], leave: [], closed: [], rejoined: [], reconnecting: [] };
      this._members = {};
      this._take(said);
      this.fast = opts.fast && said.online ? new Fast(this) : null;
    }
    Room.prototype._take = function (said) {
      this.online = !!said.online;
      this.why = said.why || '';
      this.me = said.me || null;
      this._seat = said.seat || null;
      var self = this;
      this._members = {};
      (said.members || []).forEach(function (p) { self._members[p.id] = p; });
      if (this._seat) bySeat[this._seat] = this;
    };
    Room.prototype.on = function (type, fn) {
      if (!this._on[type]) throw new Error('events are: message, join, leave, closed, rejoined, reconnecting');
      this._on[type].push(fn);
      return this;
    };
    Room.prototype.members = function () { var out = []; for (var k in this._members) out.push(this._members[k]); return out; };
    Room.prototype.send = function (value) {
      if (!this.online) return Promise.reject(new Error('this room is not online'));
      return rt('rt_send', { seat: this._seat, data: typeof value === 'string' ? value : JSON.stringify(value) });
    };
    Room.prototype.leave = function () {
      if (rooms[this.name] === this) delete rooms[this.name];
      var seat = this._seat;
      if (seat) delete bySeat[seat];
      this.online = false;
      if (this.fast) this.fast._stop();
      return seat ? rt('rt_leave', { seat: seat }).then(function () {}, function () {}) : Promise.resolve();
    };
    // One event from the arcade: the room's list, the fast lane's part, then the page's.
    Room.prototype._hear = function (ev) {
      var p = ev.member;
      if (ev.type === 'gone') return this._rejoin();
      if (ev.type === 'join' && p) { this._members[p.id] = p; if (this.fast) this.fast._meet(p); emit(this._on.join, p); return; }
      if (ev.type === 'leave' && p) {
        var now = this._members[p.id];
        if (now && now.node && p.node && now.node !== p.node) return;   // they came back through another arcade
        delete this._members[p.id];
        if (this.fast) this.fast._drop(p, true);
        emit(this._on.leave, p);
        return;
      }
      if (ev.type === 'fast') {
        if (!this.fast || !p || !this.fast._peers[p.id]) return;
        var d = ev.data;
        if (typeof ev.b64 === 'string') { try { d = unb64(ev.b64); } catch (err) { return; } }
        else if (typeof d === 'string') { try { d = JSON.parse(d); } catch (err) {} }
        emit(this.fast._on.message, d, p);
        return;
      }
      if (ev.type === 'message') {
        if (typeof ev.data === 'string' && ev.data.indexOf(RTC) === 0) { if (this.fast) this.fast._heard(p, ev.data.slice(RTC.length)); return; }
        var data = ev.data;
        if (typeof data === 'string') { try { data = JSON.parse(data); } catch (err) {} }
        else if (ev.b64) data = ev.b64;
        emit(this._on.message, data, p);
        return;
      }
      if (ev.type === 'closed') { this.online = false; emit(this._on.closed, ev.why || ''); }
    };
    // The seat was let go (the link to the arcade dropped): join again, and tell the page who left and who is here.
    Room.prototype._rejoin = function () {
      var self = this;
      if (this._rejoining || rooms[this.name] !== this) return;
      this._rejoining = true;
      delete bySeat[this._seat];
      this.online = false;
      emit(this._on.reconnecting);
      var tries = 0;
      (function again() {
        if (rooms[self.name] !== self) { self._rejoining = false; return; }
        rt('rt_join', { room: self.name, game: self._opts.game || '', fast: !!self._opts.fast }).then(function (j) {
          if (!j || !j.online) throw new Error((j && j.why) || 'offline');
          var before = self._members, was = self.me;
          if (self.fast) self.fast._stop();
          self._take(j);
          self._rejoining = false;
          if (self._opts.fast) self.fast = new Fast(self);
          emit(self._on.rejoined, self.me, null);
          if (was && self.me && was.id !== self.me.id) { /* a guest again under a new id */ }
          for (var id in before) if (!self._members[id]) emit(self._on.leave, before[id]);
          for (var id2 in self._members) if (!before[id2]) emit(self._on.join, self._members[id2]);
        }).catch(function () {
          tries++;
          setTimeout(again, Math.min(10000, 1000 * tries));
        });
      })();
    };

    // The fast lane: plain sends are newest-wins, reliable ones arrive in order.
    function Fast(room) {
      this.room = room;
      this._peers = {};      // id -> {p, state, timer}
      this._on = { message: [], peer: [] };
      this._out = [];        // hidden room messages waiting (signals)
      this._reliable = [];   // through the room, in order
      this._latest = null;   // through the room, newest only
      this._lane = [];       // to the arcade's lane, one at a time
      this._busy = false;
      this._pump = null;
      this._k = 0;
      var self = this;
      room.members().forEach(function (p) { self._meet(p); });
      this._look();
      this._lanes = setInterval(function () { self._look(); }, LANES_EVERY);
    }
    Fast.prototype.on = function (type, fn) {
      if (!this._on[type]) throw new Error('fast lane events are: message, peer');
      this._on[type].push(fn);
      return this;
    };
    Fast.prototype.peers = function () { var out = {}; for (var k in this._peers) out[k] = this._peers[k].state; return out; };
    Fast.prototype.routes = function () {
      var out = {};
      for (var k in this._peers) { var s = this._peers[k].state; out[k] = s === 'room' ? 'none' : s === 'direct' ? 'direct' : 'connecting'; }
      return Promise.resolve(out);
    };
    Fast.prototype.link = function () { return Promise.resolve({ ok: true, fast: true }); };
    Fast.prototype._stop = function () {
      for (var k in this._peers) clearTimeout(this._peers[k].timer);
      clearInterval(this._lanes);
      clearInterval(this._pump);
      this._pump = null;
      this._peers = {};
    };
    Fast.prototype._say = function (p, state) {
      var peer = this._peers[p.id];
      if (peer) { if (peer.state === state) return; peer.state = state; }
      emit(this._on.peer, p, state);
    };
    Fast.prototype._meet = function (p) {
      var room = this.room, self = this;
      if (!room.me || p.id === room.me.id || this._peers[p.id]) return;
      var peer = this._peers[p.id] = { p: p, state: '' };
      this._say(p, 'connecting');
      // No lane by then: the room carries the pair (and it goes 'direct' when a lane comes up).
      peer.timer = setTimeout(function () {
        if (self._peers[p.id] !== peer || peer.state === 'direct') return;
        self._say(p, 'room');
        self._startPump();
      }, LANE_WAIT);
    };
    Fast.prototype._drop = function (p, said) {
      var peer = this._peers[p.id];
      if (!peer) return;
      clearTimeout(peer.timer);
      delete this._peers[p.id];
      if (said) emit(this._on.peer, p, 'gone');
    };
    // Which players the arcades' lane reaches: those pairs go 'direct', the rest stay on the room.
    Fast.prototype._look = function () {
      var self = this, room = this.room;
      if (!room.online || !room._seat) return;
      rt('rt_lanes', { seat: room._seat }).then(function (r) {
        if (room.fast !== self) return;
        var up = {};
        (r && r.up || []).forEach(function (id) { up[id] = true; });
        for (var id in self._peers) {
          var peer = self._peers[id];
          if (up[id] && peer.state !== 'direct') { clearTimeout(peer.timer); self._say(peer.p, 'direct'); }
          else if (!up[id] && peer.state === 'direct') { self._say(peer.p, 'room'); self._startPump(); }
        }
      }, function () {});
    };
    Fast.prototype.send = function (value, options) {
      options = options || {};
      var room = this.room;
      if (!room.online || !room._seat) return;
      var bin = value instanceof ArrayBuffer || ArrayBuffer.isView(value);
      var data;
      if (value instanceof ArrayBuffer) data = value;
      else if (ArrayBuffer.isView(value)) data = value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength);
      else data = typeof value === 'string' ? value : JSON.stringify(value);
      if ((bin ? data.byteLength : data.length) > FAST_MAX) return;
      var to = options.to != null ? [].concat(options.to).slice(0, FAST_TO_MAX).map(String) : null;
      var lane = [], viaRoom = false;
      for (var id in this._peers) {
        if (to && to.indexOf(id) < 0) continue;
        var st = this._peers[id].state;
        if (st === 'direct') lane.push(id); else if (st === 'room') viaRoom = true;
      }
      if (lane.length) {
        var m = { seat: room._seat, to: lane, reliable: !!options.reliable };
        if (bin) m.b64 = b64(data); else m.data = data;
        this._laneSend(m);
      }
      if (!viaRoom) return;
      var d = bin ? b64(data) : data, it = { d: d };
      if (bin) it.b = 1;
      if (to) it.t = to;
      if (d.length <= 400 && JSON.stringify(it).length <= 470) {
        if (options.reliable) { if (this._reliable.length < 50) this._reliable.push(it); }
        else this._latest = it;
        this._startPump();
      }
    };
    // To the arcade one at a time, so reliable ones keep their order; a plain one still waiting is replaced by the newest.
    Fast.prototype._laneSend = function (m) {
      if (!m.reliable) {
        var key = m.to.join(',');
        for (var i = 0; i < this._lane.length; i++) if (!this._lane[i].reliable && this._lane[i].to.join(',') === key) { this._lane[i] = m; return; }
      } else if (this._lane.length >= 10000) return;
      this._lane.push(m);
      this._laneNext();
    };
    Fast.prototype._laneNext = function () {
      var self = this;
      if (this._busy || this.room.fast !== this) return;
      var m = this._lane.shift();
      if (!m) return;
      this._busy = true;
      rt('rt_fast', m).then(function () {}, function () {}).then(function () { self._busy = false; self._laneNext(); });
    };
    Fast.prototype._signal = function (to, body) {
      var text = JSON.stringify(body), k = (++this._k).toString(36), n = Math.ceil(text.length / RTC_PIECE);
      for (var i = 0; i < n; i++) this._out.push({ to: to, k: k, i: i, n: n, d: text.slice(i * RTC_PIECE, (i + 1) * RTC_PIECE) });
      this._startPump();
    };
    Fast.prototype._viaRoom = function () { for (var k in this._peers) if (this._peers[k].state === 'room') return true; return false; };
    Fast.prototype._startPump = function () {
      var self = this, room = this.room;
      if (this._pump) return;
      this._pump = setInterval(function () {
        if (room.fast !== self || !room.online) { clearInterval(self._pump); self._pump = null; return; }
        var msg = self._out.shift();
        if (!msg && self._viaRoom()) {
          var it = null;
          if (self._reliable.length) { it = self._reliable.shift(); msg = { f: 1, r: 1, d: it.d }; }
          else if (self._latest) { it = self._latest; msg = { f: 1, d: it.d }; self._latest = null; }
          if (it && it.b) msg.b = 1;
          if (it && it.t) msg.t = it.t;
        }
        if (!msg) { if (!self._viaRoom()) { clearInterval(self._pump); self._pump = null; } return; }
        rt('rt_send', { seat: room._seat, data: RTC + JSON.stringify(msg) }).catch(function () {});
      }, 340);
    };
    // A hidden fast-lane message heard in the room (from a player whose arcade the lane doesn't reach).
    Fast.prototype._heard = function (p, text) {
      var room = this.room, msg;
      try { msg = JSON.parse(text); } catch (err) { return; }
      if (!msg || typeof msg !== 'object' || !p || !room.me || p.id === room.me.id) return;
      if (msg.f) {
        if (msg.t && (!Array.isArray(msg.t) || msg.t.indexOf(room.me.id) < 0)) return;
        if (typeof msg.d !== 'string') return;
        var d = msg.d;
        try { d = msg.b ? unb64(d) : d; } catch (err) { return; }
        if (typeof d === 'string') { try { d = JSON.parse(d); } catch (err) {} }
        emit(this._on.message, d, p);
        return;
      }
      // A player asking for a direct link ('o', 'h'): this browser has none of its own, so it says 'p' (the arcades'
      // lane instead), as Arcade's window does when it can't make one.
      if (msg.to !== room.me.id || typeof msg.d !== 'string') return;
      var parts = this._parts || (this._parts = {}), key = p.id + '/' + msg.k, got = parts[key] || (parts[key] = []);
      got[msg.i | 0] = msg.d;
      var n = msg.n | 0;
      if (n < 1 || n > 8) { delete parts[key]; return; }
      for (var i = 0; i < n; i++) if (got[i] == null) return;
      delete parts[key];
      var o; try { o = JSON.parse(got.join('')); } catch (err) { return; }
      if (!o) return;
      if (o.t === 'n') { if (this._peers[p.id]) this._drop(p, true); }
      else if (o.t === 'o' || o.t === 'h') {
        if (!this._peers[p.id]) this._meet(p);
        var peer = this._peers[p.id], now = Date.now();
        if (peer && now - (peer.hinted || 0) > 1000) { peer.hinted = now; this._signal(p.id, { t: 'p' }); }
      }
    };

    // The page's events: one wait at a time while it has rooms.
    function poll() {
      if (polling) return;
      polling = true;
      (function next() {
        if (!Object.keys(rooms).length) { polling = false; return; }
        rt('rt_poll', { wait: 10000 }).then(function (r) {
          (r && r.events || []).forEach(function (ev) { var room = bySeat[ev.seat]; if (room) room._hear(ev); });
          next();
        }, function () {
          for (var k in rooms) if (rooms[k].online) { rooms[k].online = false; emit(rooms[k]._on.reconnecting); rooms[k]._rejoin(); }
          setTimeout(next, 2000);
        });
      })();
    }

    function joinOne(name, options) {
      if (rooms[name]) return Promise.resolve(rooms[name]);
      return rt('rt_join', { room: name, game: String(options.game || ''), fast: !!options.fast }).then(function (said) {
        var room = new Room(name, options, said || {});
        if (room.online) { rooms[name] = room; poll(); }
        return room;
      }, function (err) {
        return new Room(name, options, { online: false, why: String(err && err.message || err) });
      });
    }
    function join(name, options) {
      options = options || {};
      name = String(name == null ? '' : name);
      var cap = options.cap | 0;
      if (!cap) return joinOne(name, options);
      // A full room sends you on to the next of its name: town, town#2, ...
      function tryN(n) {
        var label = n === 1 ? name : name + '#' + n;
        return joinOne(label, options).then(function (room) {
          if (!room.online || n >= 50) return room;
          var others = room.members().filter(function (p) { return !room.me || p.id !== room.me.id; });
          if (others.length < cap) return room;
          return room.leave().then(function () { return tryN(n + 1); });
        });
      }
      return tryN(1);
    }
    // The page goes: its seats go at once (the browser lets them go itself, a little later, if this doesn't arrive).
    window.addEventListener('pagehide', function () {
      for (var k in rooms) {
        var s = rooms[k]._seat;
        if (s) try { wfetch(to('rt_leave'), { method: 'POST', keepalive: true, headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify({ pid: pid, seat: s }) }); } catch (e) {}
      }
    });
    var no = function () { return Promise.resolve({ ok: false, error: 'not in Arcade Browser yet' }); };
    return Object.freeze({ join: join, MAX_BYTES: 512, ring: no, ringed: function () { return Promise.resolve(null); } });
  }

  CHAINS.forEach(function (k) { api[k] = chainApi(k); });
  api.realtime = makeRealtime();
  var arcade = Object.freeze(api);
  try { Object.defineProperty(window, 'arcade', { value: arcade, writable: false, configurable: false }); } catch (e) {}
  try { window.dispatchEvent(new Event('arcade#initialized')); } catch (e) {}

  // Pages built for Arcade V1 (its site kit's propose.js and builder library) ask the window around them with
  // postMessage: {arcade: "propose", kind: "pay" | "mint"} and {arcade: "ask", op}. Here an on-chain page is the whole
  // tab, so nothing is around it: it gets a stand-in parent that takes those to this wallet, and answers come back as
  // V1's do (a message from that parent). Everything is still shown to the user first.
  if (location.href.indexOf('http://web3.localhost/') === 0 && /^\/(site|content)\//.test(location.pathname) && window.parent === window) {
    var fake = { postMessage: function (d) { setTimeout(function () { bridge(d); }, 0); } };
    var answer = function (d) {
      var ev = new Event('message');
      Object.defineProperty(ev, 'data', { value: d });
      Object.defineProperty(ev, 'source', { value: fake });
      Object.defineProperty(ev, 'origin', { value: 'http://web3.localhost' });
      window.dispatchEvent(ev);
    };
    var why = function (e) { return e && e.code === 4001 ? 'declined' : String((e && e.message) || e || 'failed'); };
    // A site's own links ({arcadeBrowse: "name.ending/path"} or an inscription id): V1's Browser goes there, on the
    // same chain. One asked for as the page loads (no click yet) takes this page's place, so Back isn't trapped.
    var loaded = 0;
    window.addEventListener('load', function () { loaded = Date.now(); });
    var browse = function (at) {
      if (at.length > 200) return;
      var to = /^[0-9a-f]{64}i\d+$/i.test(at) ? '/content/' + at : null;
      var here = /^\/site\/([a-z0-9]*)\//.exec(location.pathname);
      if (!to && here && /^([a-z0-9-]+\.)+[a-z0-9-]+(\/[A-Za-z0-9._~\/-]*)?$/i.test(at)) to = '/site/' + (/^[^\/]+\.mesh(\/|$)/i.test(at) ? '' : here[1]) + '/' + at + (at.indexOf('/') < 0 ? '/' : '');
      if (!to) return;
      if (!loaded || Date.now() - loaded < 1000) location.replace(to); else location.href = to;
    };
    var bridge = function (d) {
      if (d && typeof d === 'object' && typeof d.arcadeBrowse === 'string') return browse(d.arcadeBrowse);
      if (!d || typeof d !== 'object' || typeof d.seq !== 'number') return;
      if (d.arcade === 'propose' && d.v === 1) {
        var p = d.kind === 'pay' ? call('send', { chain: d.chain, to: d.to, amount: d.amount, label: d.label, propose: true })
          : d.kind === 'mint' ? call('mint', { chain: d.chain, launch: d.launch, label: d.label })
          : Promise.reject(new Error('the Arcade Browser takes pay and mint proposals'));
        p.then(function (r) { var y = { arcade: 'propose', seq: d.seq, ok: true, txid: String(r.txid || '') }; if (r.id) y.id = r.id; answer(y); },
          function (e) { answer({ arcade: 'propose', seq: d.seq, ok: false, error: why(e) }); });
      } else if (d.arcade === 'ask') {
        call('ask', d).then(function (r) { var y = { arcade: 'ask', seq: d.seq, ok: true }; for (var k in r) y[k] = r[k]; answer(y); },
          function (e) { answer({ arcade: 'ask', seq: d.seq, ok: false, error: why(e) }); });
      }
    };
    try { Object.defineProperty(window, 'parent', { value: fake, configurable: true }); } catch (e) {}
  }

  // An on-chain page (a site, an app, an inscription): a small "i" at its top right opens its details in the side panel.
  if (location.href.indexOf('http://web3.localhost/') === 0 && /^\/(site|content|app|_\/app|_\/inscription)\//.test(location.pathname)) {
    var host = null;
    var draw = function () {
      if (!document.documentElement || (host && host.isConnected)) return;
      host = document.createElement('div');
      var b = document.createElement('button');
      // (Set one by one: a page's own rules about styles don't stop these.)
      var put = function (el, o) { for (var k in o) el.style.setProperty(k, o[k], 'important'); };
      put(host, { all: 'initial', position: 'fixed', top: '10px', right: '10px', 'z-index': '2147483647', width: '28px', height: '28px', display: 'block' });
      put(b, { all: 'initial', 'box-sizing': 'border-box', width: '28px', height: '28px', 'border-radius': '50%', border: '1px solid #ffc42e', background: 'rgba(15,14,26,.82)', color: '#ffc42e', font: 'italic 700 16px/26px Georgia,serif', 'text-align': 'center', cursor: 'pointer', display: 'block', opacity: '.75' });
      b.textContent = 'i';
      b.title = 'About this inscription';
      b.setAttribute('aria-label', b.title);
      b.onmouseenter = function () { put(b, { opacity: '1' }); };
      b.onmouseleave = function () { put(b, { opacity: '.75' }); };
      b.onclick = function (e) {
        e.stopPropagation();
        wfetch(to('_info'), { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: '{}' }).catch(function () {});
      };
      (host.attachShadow ? host.attachShadow({ mode: 'closed' }) : host).appendChild(b);
      document.documentElement.appendChild(host);
    };
    document.addEventListener('DOMContentLoaded', draw);
    window.addEventListener('load', function () { draw(); setTimeout(draw, 1500); });
  }

  // Website logins (passwords.rs): after a login form is sent the browser offers to keep it; on the site's login page
  // its kept login is filled in. Websites only (https), never on-chain pages; the browser decides the rest.
  var web = location.protocol === 'https:' || location.protocol === 'http:' && /^(localhost|127\.0\.0\.1)$/.test(location.hostname);
  if (web && location.hostname !== 'web3.localhost' && location.hostname !== 'arcadewallet.localhost') {
    var seen = function (el) { return !!(el && (el.offsetWidth || el.offsetHeight || el.getClientRects().length)); };
    var userOf = function (pw) {
      var root = pw.form || document;
      var ins = Array.prototype.filter.call(root.querySelectorAll('input'), function (i) {
        return /^(text|email|tel|)$/i.test(i.type || '') && seen(i) && i !== pw;
      });
      var named = ins.filter(function (i) { return /username|email/i.test((i.autocomplete || '') + ' ' + (i.name || '') + ' ' + (i.id || '')); });
      var before = ins.filter(function (i) { return i.compareDocumentPosition(pw) & 4; });
      return named[0] || before[before.length - 1] || ins[0] || null;
    };
    var lastOffer = '';
    var offer = function (root) {
      var pws = Array.prototype.filter.call((root || document).querySelectorAll('input[type=password]'), function (i) { return i.value; });
      if (!pws.length) return;
      // A new password (sign-up, change) is the one to keep.
      var pw = pws.filter(function (i) { return /new-password/i.test(i.autocomplete || ''); }).pop() || pws[pws.length - 1];
      var u = userOf(pw);
      var key = (u ? u.value : '') + '\n' + pw.value;
      if (key === lastOffer) return;
      lastOffer = key;
      try { wfetch(to('_pw_offer'), { method: 'POST', keepalive: true, headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify({ user: u ? u.value : '', pass: pw.value }) }).catch(function () {}); } catch (e) {}
    };
    document.addEventListener('submit', function (e) { offer(e.target); }, true);
    document.addEventListener('click', function (e) {
      var b = e.target && e.target.closest && e.target.closest('button, input[type=submit], [role=button]');
      if (b) setTimeout(function () { offer(b.form || document); }, 0);
    }, true);
    document.addEventListener('keydown', function (e) {
      if (e.key === 'Enter' && e.target && e.target.type === 'password') setTimeout(function () { offer(e.target.form || document); }, 0);
    }, true);
    var setVal = function (el, v) {
      var d = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
      d.set.call(el, v);
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    };
    // A saved login is never filled in by itself: a small box by the form offers it (closed to the page's own code),
    // and only the user's own click on it fills the form (security review AB-14).
    var asked = false, attach = Element.prototype.attachShadow, mk = document.createElement.bind(document);
    var offerBox = function (pw, user, locked) {
      var host = mk('arcade-login'), root = attach.call(host, { mode: 'closed' });
      var r = pw.getBoundingClientRect();
      host.style.cssText = 'all:initial;position:fixed;z-index:2147483647;left:' + Math.max(4, Math.min(r.left, innerWidth - 300)) + 'px;top:' + Math.min(r.bottom + 6, innerHeight - 60) + 'px';
      var box = mk('div'), what = mk('div'), who = mk('b'), ok = mk('button'), no = mk('button');
      box.style.cssText = 'font:13px system-ui,sans-serif;color:#eee;background:#1d2130;border:1px solid #3a4156;border-radius:10px;padding:10px 12px;box-shadow:0 6px 24px #0008;max-width:280px';
      what.textContent = 'Log in with saved details';
      who.textContent = user || (locked ? '(unlock the wallet to fill it in)' : '');
      who.style.cssText = 'display:block;margin:4px 0 8px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap';
      ok.textContent = 'OK'; no.textContent = 'Not now';
      ok.style.cssText = 'font:inherit;background:#e0b23a;color:#111;border:0;border-radius:7px;padding:5px 14px;margin-right:6px;cursor:pointer';
      no.style.cssText = 'font:inherit;background:transparent;color:#bbb;border:1px solid #555;border-radius:7px;padding:5px 10px;cursor:pointer';
      box.append(what, who, ok, no); root.append(box);
      var shut = function () { host.remove(); };
      no.addEventListener('click', shut);
      ok.addEventListener('click', function (e) {
        if (!e.isTrusted) return; // (only the user's own click)
        shut();
        call('_pw_fill').then(function (r) {
          var l = r && r.logins && (r.logins.filter(function (x) { return x.user === user; })[0] || r.logins[0]);
          if (!l || !pw.isConnected) return;
          var u = userOf(pw);
          if (u && l.user) setVal(u, l.user);
          setVal(pw, l.pass);
          lastOffer = (l.user || '') + '\n' + l.pass;
        }).catch(function () {});
      });
      (document.body || document.documentElement).appendChild(host);
      setTimeout(shut, 60000);
    };
    var fill = function () {
      if (asked) return;
      var pw = Array.prototype.filter.call(document.querySelectorAll('input[type=password]'), function (i) { return seen(i) && !/new-password/i.test(i.autocomplete || ''); })[0];
      if (!pw) return;
      asked = true;
      call('_pw_users').then(function (r) {
        var u = r && r.users && r.users[0];
        if (u == null || pw.value) return;
        offerBox(pw, u, !!r.locked);
      }).catch(function () {});
    };
    document.addEventListener('DOMContentLoaded', fill);
    window.addEventListener('load', fill);
    // (Pages that draw their login form later.)
    var looks = 0, timer = setInterval(function () { fill(); if (asked || ++looks > 20) clearInterval(timer); }, 750);
  }

  // A click on the page closes the browser's open menu or suggestions (they are drawn above the page). At most once a second.
  var poked = 0;
  window.addEventListener('pointerdown', function (e) {
    if (!e.isTrusted) return;
    var now = Date.now();
    if (now - poked < 1000) return;
    poked = now;
    wfetch(to('_key'), { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: '{"key":"pointer"}' }).catch(function () {});
  }, true);

  // The browser's own shortcuts work while a page has the keyboard.
  window.addEventListener('keydown', function (e) {
    if (!e.isTrusted) return; // (a key press made up by the page isn't passed on)
    var k = (e.key || '').toLowerCase(), c = e.ctrlKey || e.metaKey, s = null;
    if (c && e.shiftKey && (k === 'n' || k === 'b' || k === 't')) s = 'ctrl+shift+' + k;
    else if (c && !e.altKey && ['t', 'w', 'l', 'd', 's', 'o', 'f', 'h', 'j', 'tab', 'p'].indexOf(k) >= 0) s = (e.shiftKey && k === 'tab' ? 'ctrl+shift+' : 'ctrl+') + k;
    else if (k === 'f12' || k === 'f6' || k === 'f11' || k === 'f10') s = k;
    if (!s) return;
    e.preventDefault();
    e.stopPropagation();
    wfetch(to('_key'), { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: JSON.stringify({ key: s }) }).catch(function () {});
  }, true);
})();
