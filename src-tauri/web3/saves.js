// Local storage for a page that is on a chain. Such a page runs in an opaque origin, where the engine's own localStorage
// is refused; this stands in for it, for this page alone (saves.rs puts it first in the page, with what the site saved).
(function (init) {
  'use strict';
  var KEYS = 1000, KEY = 256, VALUE = 65536, TOTAL = 1048576;
  var post = window.fetch && window.fetch.bind(window), later = setTimeout.bind(window);
  var full = function (why) { throw new DOMException(why, 'QuotaExceededError'); };
  function shelf(start, changed) {
    var m = new Map(Object.entries(start)), size = 0;
    m.forEach(function (v, k) { size += k.length + v.length; });
    var api = {
      getItem: function (k) { k = String(k); return m.has(k) ? m.get(k) : null; },
      setItem: function (k, v) {
        k = String(k); v = String(v);
        var was = m.has(k) ? k.length + m.get(k).length : 0;
        if (!k || k.length > KEY) full('A key is 1 to ' + KEY + ' characters.');
        if (v.length > VALUE) full('A value is at most ' + VALUE + ' characters.');
        if (!was && m.size >= KEYS) full('A site keeps at most ' + KEYS + ' keys.');
        if (size - was + k.length + v.length > TOTAL) full('A site keeps at most ' + TOTAL + ' characters in all.');
        if (was && m.get(k) === v) return;
        size += k.length + v.length - was;
        m.set(k, v);
        changed(k, v);
      },
      removeItem: function (k) {
        k = String(k);
        if (!m.has(k)) return;
        size -= k.length + m.get(k).length;
        m.delete(k);
        changed(k, null);
      },
      clear: function () { Array.from(m.keys()).forEach(api.removeItem); },
      key: function (n) { var k = Array.from(m.keys())[n >>> 0]; return k === undefined ? null : k; }
    };
    var own = function (p) { return typeof p === 'string' && !(p in api) && p !== 'length' && m.has(p); };
    return new Proxy(Object.create(window.Storage ? Storage.prototype : null), {
      get: function (t, p) { return p === 'length' ? m.size : Object.prototype.hasOwnProperty.call(api, p) ? api[p] : own(p) ? m.get(p) : typeof p === 'symbol' ? t[p] : Object.prototype[p]; },
      set: function (t, p, v) { if (typeof p === 'string') api.setItem(p, v); return true; },
      has: function (t, p) { return own(p) || p in api || p === 'length'; },
      deleteProperty: function (t, p) { if (typeof p === 'string') api.removeItem(p); return true; },
      ownKeys: function () { return Array.from(m.keys()); },
      getOwnPropertyDescriptor: function (t, p) { return typeof p === 'string' && m.has(p) ? { value: m.get(p), writable: true, enumerable: true, configurable: true } : undefined; }
    });
  }
  // The first change goes at once (its page may be closed next), what follows soon after together.
  var waiting = {}, any = false, timer = 0, sent = 0, closing = false;
  function send() {
    clearTimeout(timer);
    timer = 0;
    if (!any) return;
    var said = { items: waiting, title: String(document.title || '').slice(0, 120) };
    waiting = {};
    any = false;
    sent = Date.now();
    SEND
  }
  var kept = shelf(init.items, function (k, v) {
    Object.defineProperty(waiting, k, { value: v, enumerable: true, configurable: true, writable: true });
    any = true;
    if (timer) return;
    if (closing || Date.now() - sent > 150) { timer = -1; Promise.resolve().then(send); } else timer = later(send, 150);
  });
  var brief = shelf({}, function () {});
  var put = function (name, v) { try { Object.defineProperty(window, name, { configurable: true, enumerable: true, get: function () { return v; } }); } catch (e) { /* as it was */ } };
  put('localStorage', kept);
  put('sessionStorage', brief);
  // (What the page saves as it closes goes at once, each time. A page gone back to is open again.)
  window.addEventListener('beforeunload', function () { closing = true; send(); later(function () { closing = false; }, 1000); });
  window.addEventListener('pagehide', function () { closing = true; send(); });
  window.addEventListener('pageshow', function () { closing = false; });
  document.addEventListener('visibilitychange', function () { if (document.visibilityState === 'hidden') send(); });
})
