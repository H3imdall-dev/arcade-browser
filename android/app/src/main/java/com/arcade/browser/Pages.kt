package com.arcade.browser

import android.net.Uri
import android.util.Base64
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import org.json.JSONObject
import java.io.ByteArrayInputStream

/** What the pages are given: the browser's own from the engine, and the script each page starts with. */
object Pages {
    const val FRAME = "http://frame.localhost"
    const val WEB3 = "web3.localhost"
    const val WALLET = "arcadewallet.localhost"

    private val TYPES = mapOf("html" to "text/html", "js" to "text/javascript", "css" to "text/css", "png" to "image/png", "svg" to "image/svg+xml", "jpg" to "image/jpeg", "webp" to "image/webp")
    private const val CSP = "default-src 'self'; img-src 'self' data: blob: http://web3.localhost https: http:; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' http://web3.localhost; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'"

    fun plain(code: Int, why: String, text: String = why) =
        WebResourceResponse("text/plain", "utf-8", code, why, mapOf("Cache-Control" to "no-store"), ByteArrayInputStream(text.toByteArray()))

    /** The frame's own files (the app's assets). */
    fun frame(app: App, u: Uri): WebResourceResponse {
        val p = (u.path ?: "/").trim('/').ifEmpty { "phone.html" }
        if (p.contains("..")) return plain(404, "Not found")
        val type = TYPES[p.substringAfterLast('.')] ?: "application/octet-stream"
        return try {
            WebResourceResponse(type, if (type.startsWith("text/")) "utf-8" else null, 200, "OK", mapOf("Content-Security-Policy" to CSP, "Cache-Control" to "no-store"), app.assets.open(p))
        } catch (e: java.io.IOException) {
            plain(404, "Not found")
        }
    }

    /** A page's reading of web3.localhost, with the engine's status and headers (its sandbox among them). */
    fun web3(app: App, label: String, r: WebResourceRequest): WebResourceResponse {
        // (Posts come by the page's script, which has their words: here Android leaves them out.)
        if (r.method != "GET" && r.method != "HEAD") return plain(405, "Not allowed")
        var url = r.url.toString()
        // A test page loaded again: its folder as it is now (TestPages).
        if (r.isForMainFrame && r.url.path.orEmpty().startsWith("/_test/")) TestPages.refresh(app, r.url.path.orEmpty())
        for (hop in 0..4) {
            val a = app.pool.submit<Engine.Answer> { Engine.ask(label, r.method, url, if (r.isForMainFrame) r.requestHeaders + ("Sec-Fetch-Dest" to "document") else r.requestHeaders) }.get()
            if (a.status in 300..399) {
                val to = Uri.parse(java.net.URI(url).resolve(a.header("Location") ?: "/").toString())
                // Android takes no redirect from an app: a page is sent on by a page, a picture read from where it is.
                if (r.isForMainFrame) {
                    val html = "<!doctype html><meta charset=utf-8><body style='background:#0f0e1a'><script>location.replace(${JSONObject.quote(to.toString()).replace("<", "\\u003c")})</script>"
                    return WebResourceResponse("text/html", "utf-8", 200, "OK", mapOf("Cache-Control" to "no-store"), ByteArrayInputStream(html.toByteArray()))
                }
                if (to.host != WEB3) return plain(502, "Bad redirect")
                url = to.toString()
                continue
            }
            val type = a.header("Content-Type") ?: "application/octet-stream"
            val charset = Regex("charset=\"?([\\w-]+)").find(type)?.groupValues?.get(1)
            val headers = a.headers.filterKeys { !it.equals("content-type", true) && !it.equals("content-length", true) }
            return WebResourceResponse(type.substringBefore(';').trim(), charset, a.status, if (a.status < 400) "OK" else "Error", headers, a.stream())
        }
        return plain(508, "Loop")
    }

    /**
     * First in every page: posts to the wallet and to the browser's own pages go through the app, with the page's origin
     * as Android tells it (never as the page does); files a page makes itself are saved to Downloads; its icon is told.
     */
    const val SCRIPT = """
(function () {
  var port = window.__arcade;
  if (!port) return;
  var send = port.postMessage.bind(port), wait = {}, n = 0, real = window.fetch;
  port.onmessage = function (e) { var m = JSON.parse(e.data), f = wait[m.id]; if (f) { delete wait[m.id]; f(m); } };
  window.fetch = function (input, init) {
    var self = this, args = arguments, url, method;
    try {
      url = new URL(typeof input === 'string' || input instanceof URL ? input : input.url, document.baseURI);
      method = String((init && init.method) || (input && input.method) || 'GET').toUpperCase();
    } catch (e) { return real.apply(self, args); }
    if (method !== 'POST' || (url.host !== '$WALLET' && url.host !== '$WEB3')) return real.apply(self, args);
    var b = init && init.body;
    return (typeof b === 'string' ? Promise.resolve(b) : new Request(input, init).text()).then(function (body) {
      return new Promise(function (done, fail) {
        var id = ++n;
        wait[id] = function (m) {
          if (!m.status) return fail(new TypeError('Failed to fetch'));
          done(new Response(m.body, { status: m.status, headers: { 'Content-Type': m.type || 'text/plain' } }));
        };
        send(JSON.stringify({ id: id, url: url.href, body: body }));
      });
    });
  };
  // A file made in the page (a "blob:" or "data:" link with a download name).
  var save = function (a) {
    if (!a || !a.hasAttribute('download') || !/^(blob|data):/.test(a.href)) return false;
    var name = a.download || 'file';
    real(a.href).then(function (r) { return r.blob(); }).then(function (b) {
      var f = new FileReader();
      f.onload = function () { send(JSON.stringify({ save: name, type: b.type, data: String(f.result).split(',')[1] || '' })); };
      f.readAsDataURL(b);
    });
    return true;
  };
  document.addEventListener('click', function (e) {
    if (e.defaultPrevented) return;
    var a = e.target && e.target.closest && e.target.closest('a[download]');
    if (save(a)) e.preventDefault();
  });
  var click = HTMLElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () { if (this.isConnected || !save(this)) click.call(this); };
  if (window.top === window) {
    var told = '', tell = function () {
      var l = document.querySelector('link[rel~="icon" i],link[rel="apple-touch-icon" i]');
      var v = JSON.stringify({ meta: 1, icon: l ? l.href.slice(0, 4000) : location.protocol === 'https:' ? location.origin + '/favicon.ico' : '', title: document.title.slice(0, 300), url: location.href });
      if (v !== told) { told = v; send(v); }
    };
    window.addEventListener('DOMContentLoaded', tell);
    window.addEventListener('load', function () { tell(); setTimeout(tell, 1500); });
    setInterval(function () { if (!document.hidden) tell(); }, 4000);
  }
})();
"""

    fun decode(data: String): ByteArray = Base64.decode(data, Base64.DEFAULT)
}
