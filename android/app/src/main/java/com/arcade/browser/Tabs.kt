package com.arcade.browser

import android.annotation.SuppressLint
import android.app.DownloadManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Message
import android.view.View
import android.webkit.ConsoleMessage
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.ProfileStore
import androidx.webkit.ScriptHandler
import androidx.webkit.UserAgentMetadata
import androidx.webkit.WebMessageCompat
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener

/** The tabs' pages: an Android WebView each, behind the frame. */
class Tabs(private val w: Main) {
    private val app get() = w.app
    private val views = LinkedHashMap<String, WebView>()
    private val private = HashSet<String>()
    /** When the user last touched each tab's page. */
    private val touched = HashMap<String, Long>()
    /** The tabs shown as on a computer, and what makes their pages wide. */
    private val wide = HashMap<String, ScriptHandler>()
    /** What each tab's page wrote to its console, for the developer view, and how many lines went before. */
    private class Log { val lines = ArrayList<JSONObject>(); var gone = 0 }
    private val logs = HashMap<String, Log>()
    private val watched = HashSet<String>()
    private var next = 1
    var front: String? = null
        private set
    private val provider by lazy { app.assets.open("provider.js").reader().readText() }
    private val profiles = WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)

    fun get(label: String) = views[label]
    val shown get() = front?.let { views[it] }

    fun open(url: String, priv: Boolean): String {
        if (priv && !profiles) error("Private tabs need a newer “Android System WebView”: update it in the Play Store")
        val label = "tab-${next++}"
        if (priv) private.add(label)
        app.line.execute { Engine.tab(if (priv) "private" else "open", label, "") }
        val v = make(label, priv)
        views[label] = v
        w.hole.addView(v, 0)
        show(label)
        v.loadUrl(url)
        return label
    }

    fun go(label: String, url: String) {
        (views[label] ?: error("no such tab")).loadUrl(url)
    }

    fun show(label: String) {
        front = label.takeIf { it in views }
        for ((k, v) in views) {
            val on = k == front
            v.visibility = if (on) View.VISIBLE else View.INVISIBLE
            if (on) v.onResume() else v.onPause()
        }
        app.line.execute { Engine.tab("front", label, "") }
    }

    /** The page of a tab that isn't in front, drawn small: it is awake for a moment, behind the open frame. */
    fun picture(label: String, done: (Bitmap?) -> Unit) {
        val v = views[label]
        if (v == null || v.width < 10 || v.height < 10) return done(null)
        v.visibility = View.VISIBLE
        v.onResume()
        app.main.postDelayed({
            val bmp = runCatching {
                val k = 420f / v.width
                val b = Bitmap.createBitmap(420, (minOf(v.height, v.width * 5 / 4) * k).toInt(), Bitmap.Config.ARGB_8888)
                android.graphics.Canvas(b).apply {
                    drawColor(0xFFFFFFFF.toInt())
                    scale(k, k)
                    translate(-v.scrollX.toFloat(), -v.scrollY.toFloat())
                }.let(v::draw)
                b
            }.getOrNull()
            if (views[label] === v && front != label) {
                v.visibility = View.INVISIBLE
                v.onPause()
            }
            done(bmp)
        }, 500)
    }

    fun close(label: String) {
        val v = views.remove(label) ?: return
        if (front == label) front = null
        w.hole.removeView(v)
        v.stopLoading()
        v.destroy()
        app.line.execute { Engine.tab("close", label, "") }
        touched.remove(label)
        wide.remove(label)
        logs.remove(label)
        watched.remove(label)
        if (private.remove(label) && private.isEmpty()) forget()
    }

    fun closeAll() = views.keys.toList().forEach(::close)

    /** What private tabs kept goes with the last of them. */
    fun forget() {
        if (!profiles) return
        // (Its pages take a moment to be gone.)
        app.main.postDelayed({ if (private.isEmpty()) runCatching { ProfileStore.getInstance().deleteProfile("private") } }, 1500)
    }

    fun act(label: String, what: String) {
        val v = views[label] ?: error("no such tab")
        when (what) {
            "back" -> v.goBack()
            "forward" -> v.goForward()
            "reload" -> v.reload()
            "stop" -> v.stopLoading()
            "print" -> w.print(v)
            "desktop" -> desktop(label, v, true)
            "mobile" -> desktop(label, v, false)
            else -> error("unknown")
        }
    }

    /** Pages as on a computer: named so to the site, and laid out wide whatever width the page asks for. */
    private fun desktop(label: String, v: WebView, on: Boolean) {
        v.settings.userAgentString = agent(v, on)
        if (WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) {
            val m = UserAgentMetadata.Builder(WebSettingsCompat.getUserAgentMetadata(v.settings)).setMobile(!on)
            if (on) m.setPlatform("Linux").setPlatformVersion("").setModel("") else m.setPlatform("Android").setPlatformVersion(Build.VERSION.RELEASE).setModel(Build.MODEL)
            WebSettingsCompat.setUserAgentMetadata(v.settings, m.build())
        }
        wide.remove(label)?.remove()
        if (on) wide[label] = WebViewCompat.addDocumentStartJavaScript(v, WIDE, setOf("*"))
        // (en.m.wikipedia.org stays the phone's page whoever asks for it.)
        val u = v.url.orEmpty()
        val full = if (on) u.replaceFirst(Regex("^(https?://[^/.]+)\\.m\\.(?=[^/]+\\.)"), "$1.") else u
        // (Opened zoomed out, the whole page in sight. A reload would keep the zoom the page has.)
        v.setInitialScale(if (on) v.width * 100 / 1100 else 0)
        if (full.startsWith("http")) v.loadUrl(full) else v.reload()
    }

    /** Runs one of the developer view's own scripts in a tab's page. */
    fun run(label: String, code: String, done: (Any?) -> Unit) =
        (views[label] ?: error("no such tab")).evaluateJavascript(code) { r -> done(runCatching { JSONTokener(r ?: "null").nextValue() }.getOrNull()) }

    /** The console's lines from number `from` on. */
    fun logs(label: String, from: Int): JSONObject {
        val l = logs[label] ?: Log()
        return JSONObject().put("to", l.gone + l.lines.size).put("list", JSONArray(l.lines.drop((from - l.gone).coerceIn(0, l.lines.size))))
    }

    /** From here on this tab's console writes out objects (Android's own gives "[object Object]"). */
    fun dev(label: String) {
        val v = views[label] ?: return
        if (watched.add(label)) WebViewCompat.addDocumentStartJavaScript(v, CONSOLE, setOf("*"))
        v.evaluateJavascript(CONSOLE, null)
    }

    /** As Chrome names itself: some sites turn the plain WebView away. */
    private fun agent(v: WebView, desktop: Boolean): String {
        val ua = WebSettings.getDefaultUserAgent(v.context).replace("; wv)", ")").replace(Regex("Version/[\\d.]+ "), "")
        return if (desktop) ua.replace(Regex("\\(Linux; Android[^)]*\\)"), "(X11; Linux x86_64)").replace(" Mobile ", " ") else ua
    }

    private fun load(label: String, url: String, loading: Boolean) =
        w.tell("tab-load", JSONObject().put("tab", label).put("url", url).put("loading", loading).toString())

    private fun nav(label: String, v: WebView) =
        w.tell("phone-nav", JSONObject().put("tab", label).put("back", v.canGoBack()).put("forward", v.canGoForward()).toString())

    @SuppressLint("SetJavaScriptEnabled", "ClickableViewAccessibility")
    private fun make(label: String, priv: Boolean): WebView {
        val v = WebView(w)
        if (priv) {
            ProfileStore.getInstance().getOrCreateProfile("private")
            WebViewCompat.setProfile(v, "private")
        }
        v.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            setSupportZoom(true)
            builtInZoomControls = true
            displayZoomControls = false
            useWideViewPort = true
            loadWithOverviewMode = true
            setSupportMultipleWindows(true)
            javaScriptCanOpenWindowsAutomatically = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            allowFileAccess = false
            allowContentAccess = true
            setGeolocationEnabled(false)
            userAgentString = agent(v, false)
        }
        // (Pages of the chains are dark while they load, sites white as everywhere.)
        v.setBackgroundColor(0xFFFFFFFF.toInt())
        if (!priv) CookieManager.getInstance().setAcceptThirdPartyCookies(v, false)
        WebViewCompat.addWebMessageListener(v, "__arcade", setOf("*")) { _, m, from, main, reply -> heard(label, m, from, main, reply) }
        WebViewCompat.addDocumentStartJavaScript(v, Pages.SCRIPT + "\n" + provider, setOf("*"))
        // On-chain pages that name no width are laid out to the phone's (a phone browser would lay them out 980 wide).
        WebViewCompat.addDocumentStartJavaScript(v, FIT, setOf("http://web3.localhost"))
        v.setOnTouchListener { _, _ -> touched[label] = System.currentTimeMillis(); false }
        v.setOnLongClickListener { held(v) }
        v.setDownloadListener { url, ua, cd, type, _ -> download(label, url, ua, cd, type) }
        v.setFindListener { at, n, done -> if (done) w.tell("phone-found", JSONObject().put("at", if (n > 0) at + 1 else 0).put("of", n).toString()) }
        v.webViewClient = Client(label)
        v.webChromeClient = Chrome(label)
        return v
    }

    /** A page's post, or file, or name (Pages.SCRIPT). */
    private fun heard(label: String, m: WebMessageCompat, from: Uri, main: Boolean, reply: JavaScriptReplyProxy) {
        val j = runCatching { JSONObject(m.data ?: "") }.getOrNull() ?: return
        // (A sandboxed page has no origin: "null", as browsers write it.)
        val origin = if (from.scheme.isNullOrEmpty() || from.host.isNullOrEmpty()) "null" else from.toString().trimEnd('/')
        if (j.has("meta")) {
            if (main) w.tell("tab-meta", JSONObject().put("tab", label).put("url", j.optString("url")).put("title", j.optString("title")).put("icon", j.optString("icon")).toString())
            return
        }
        if (j.has("save")) {
            // Only just after a touch: a page can't fill the phone by itself.
            if (System.currentTimeMillis() - (touched[label] ?: 0) > 15_000) return
            val name = j.getString("save")
            return keep(label, "blob:$name", name, j.optString("type").ifEmpty { "application/octet-stream" }) { Pages.decode(j.getString("data")).inputStream() }
        }
        val id = j.optInt("id")
        val u = Uri.parse(j.optString("url"))
        app.pool.execute {
            val out = JSONObject().put("id", id)
            // The wallet hears the page in the tab, never a frame inside it.
            if (u.scheme == "http" && (u.host == Pages.WEB3 || (u.host == Pages.WALLET && main))) {
                runCatching {
                    // (After what was told of the tab before: which page it is on.)
                    app.line.submit {}.get()
                    Engine.ask(label, "POST", u.toString(), mapOf("Origin" to origin, "Content-Type" to "application/json"), j.optString("body").toByteArray())
                }.onSuccess { out.put("status", it.status).put("type", it.header("Content-Type")).put("body", String(it.bytes())) }
            }
            app.main.post { runCatching { reply.postMessage(out.toString()) } }
        }
    }

    /** A link or a picture held down: what to do with it. Words are selected, as always. */
    private fun held(v: WebView): Boolean {
        val h = v.hitTestResult
        val at = h.extra ?: return false
        return when (h.type) {
            WebView.HitTestResult.SRC_ANCHOR_TYPE -> { ask(at, null); true }
            WebView.HitTestResult.IMAGE_TYPE -> { ask(null, at); true }
            WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE -> {
                val m = android.os.Handler(app.mainLooper) { ask(it.data.getString("url"), at); true }.obtainMessage()
                v.requestFocusNodeHref(m)
                true
            }
            else -> false
        }
    }

    private fun ask(url: String?, img: String?) = w.tell("phone-held", JSONObject().put("url", url ?: "").put("img", img ?: "").toString())

    fun savePicture(label: String, url: String) = download(label, url, null, null, null)

    private fun download(label: String, url: String, ua: String?, cd: String?, type: String?) {
        val u = Uri.parse(url)
        val name = Files.clean(URLUtil.guessFileName(url, cd, type))
        when (u.scheme) {
            "data" -> {
                val kind = url.substringAfter("data:").substringBefore(',').substringBefore(';').ifEmpty { "application/octet-stream" }
                val end = android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(kind) ?: "bin"
                keep(label, url.take(60), "file.$end", kind) {
                    val d = url.substringAfter(',')
                    (if (url.substringBefore(',').endsWith(";base64")) Pages.decode(Uri.decode(d)) else Uri.decode(d).toByteArray()).inputStream()
                }
            }
            "http", "https" -> {
                if (u.host == Pages.WEB3) return keep(label, url, name, type ?: "application/octet-stream") { Engine.ask(label, "GET", url, emptyMap()).stream() }
                if (u.host?.endsWith(".localhost") == true) return
                val r = DownloadManager.Request(u).setTitle(name).setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                type?.let { r.setMimeType(it) }
                if (label !in private) CookieManager.getInstance().getCookie(url)?.let { r.addRequestHeader("Cookie", it) }
                (ua ?: views[label]?.settings?.userAgentString)?.let { r.addRequestHeader("User-Agent", it) }
                if (Build.VERSION.SDK_INT >= 29) r.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name) else r.setDestinationInExternalFilesDir(w, Environment.DIRECTORY_DOWNLOADS, name)
                runCatching { (w.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager).enqueue(r) }
                    .onSuccess { got(label, url, name, "started"); w.downloading(it, label, url, name) }
                    .onFailure { w.say("It couldn't be downloaded: ${it.message}") }
            }
        }
    }

    private fun keep(label: String, url: String, name: String, type: String, from: () -> java.io.InputStream) {
        app.pool.execute {
            runCatching { Files.keep(app, name, type, from()) }
                .onSuccess { app.main.post { got(label, url, it, "done") } }
                .onFailure { e -> app.main.post { w.say("It couldn't be saved: ${e.message}") } }
        }
    }

    fun got(label: String, url: String, path: String, state: String) =
        w.tell("download", JSONObject().put("tab", label).put("url", url).put("path", path).put("state", state).toString())

    /** Another app's kind of link (mail, a call, a shop): handed to it, when the user touched the page. */
    private fun other(u: Uri, touch: Boolean): Boolean {
        if (!touch) return true
        runCatching {
            val i = if (u.scheme == "intent") Intent.parseUri(u.toString(), Intent.URI_INTENT_SCHEME) else Intent(Intent.ACTION_VIEW, u)
            i.addCategory(Intent.CATEGORY_BROWSABLE)
            i.component = null
            i.selector = null
            i.flags = Intent.FLAG_ACTIVITY_NEW_TASK
            w.startActivity(i)
        }.onFailure { w.say("No app on this phone opens ${u.scheme}: links") }
        return true
    }

    private inner class Client(val label: String) : WebViewClient() {
        override fun shouldInterceptRequest(v: WebView, r: WebResourceRequest): WebResourceResponse? {
            val host = r.url.host ?: return null
            if (host == Pages.WEB3) return runCatching { Pages.web3(app, label, r) }.getOrElse { Pages.plain(502, "Error", it.toString()) }
            // (The frame's files and the wallet are nothing a page may read.)
            return if (host == Pages.WALLET || host == "frame.localhost") Pages.plain(404, "Not found") else null
        }

        override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest): Boolean = when (r.url.scheme) {
            "http", "https", "about", "data", "blob" -> r.url.host == "frame.localhost"
            "javascript", "file", "content" -> true
            else -> other(r.url, r.hasGesture())
        }

        override fun onPageStarted(v: WebView, url: String, icon: Bitmap?) {
            logs.remove(label)
            app.line.execute { Engine.tab("leave", label, ""); Engine.tab("url", label, url) }
            load(label, url, true)
            nav(label, v)
        }

        override fun doUpdateVisitedHistory(v: WebView, url: String, again: Boolean) {
            app.line.execute { Engine.tab("url", label, url) }
            if (v.progress == 100) load(label, url, false)
            nav(label, v)
        }

        override fun onPageFinished(v: WebView, url: String) {
            load(label, url, false)
            nav(label, v)
        }

        /** The page's own process ended (the phone was short of memory): the tab is opened again when it is next shown. */
        override fun onRenderProcessGone(v: WebView, d: RenderProcessGoneDetail): Boolean {
            close(label)
            w.tell("phone-gone", JSONObject().put("tab", label).toString())
            return true
        }
    }

    private inner class Chrome(val label: String) : WebChromeClient() {
        /** The icon the page is shown with: a favourite's picture (never from a private tab). */
        override fun onReceivedIcon(v: WebView, icon: Bitmap) {
            val url = v.url ?: return
            if (label in private || !url.startsWith("https://") || icon.width < 16) return
            val k = 96f / maxOf(icon.width, icon.height)
            val b = if (k < 1) Bitmap.createScaledBitmap(icon, maxOf(1, (icon.width * k).toInt()), maxOf(1, (icon.height * k).toInt()), true) else icon
            val out = java.io.ByteArrayOutputStream()
            if (!b.compress(Bitmap.CompressFormat.PNG, 100, out)) return
            val pic = "data:image/png;base64," + android.util.Base64.encodeToString(out.toByteArray(), android.util.Base64.NO_WRAP)
            w.tell("tab-icon", JSONObject().put("tab", label).put("url", url).put("pic", pic).toString())
        }

        override fun onConsoleMessage(m: ConsoleMessage): Boolean {
            val l = logs.getOrPut(label) { Log() }
            val text = m.message().orEmpty()
            val at = text.lastIndexOf('\u0001')
            val from = if (at >= 0) text.substring(at + 1) else if (m.sourceId().isNullOrEmpty()) "" else "${m.sourceId()}:${m.lineNumber()}"
            l.lines.add(JSONObject().put("l", m.messageLevel().name).put("t", (if (at >= 0) text.substring(0, at) else text).take(4000)).put("s", from.take(300)))
            if (l.lines.size > 400) { l.lines.removeAt(0); l.gone++ }
            return true
        }

        override fun onProgressChanged(v: WebView, p: Int) = w.tell("phone-progress", JSONObject().put("tab", label).put("p", p).toString())

        override fun onCreateWindow(v: WebView, dialog: Boolean, touch: Boolean, m: Message): Boolean {
            if (!touch) return false
            // The address it wants is told by a view of no tab, which loads nothing.
            val t = WebView(w)
            t.webViewClient = object : WebViewClient() {
                var done = false
                fun take(u: Uri) {
                    if (done || u.scheme == "about") return
                    done = true
                    if (u.scheme == "http" || u.scheme == "https") {
                        w.tell("open-tab", JSONObject().put("url", u.toString()).put("from", label).put("private", label in private).toString())
                    } else other(u, true)
                    app.main.post { t.destroy() }
                }
                override fun shouldOverrideUrlLoading(x: WebView, r: WebResourceRequest): Boolean { take(r.url); return true }
                override fun shouldInterceptRequest(x: WebView, r: WebResourceRequest): WebResourceResponse {
                    app.main.post { take(r.url) }
                    return Pages.plain(404, "Not found", "")
                }
            }
            (m.obj as WebView.WebViewTransport).webView = t
            m.sendToTarget()
            return true
        }

        override fun onShowFileChooser(v: WebView, cb: ValueCallback<Array<Uri>>, p: FileChooserParams) = w.choose(cb, p)
        override fun onShowCustomView(v: View, cb: CustomViewCallback) = w.full(v, cb)
        override fun onHideCustomView() = w.full(null, null)
    }
}

/** An on-chain page (web3.localhost) with no viewport of its own gets the phone's width; desktop mode's WIDE then
 *  widens it as it does any page's. */
private const val FIT = """(()=>{if(top!==self)return;const add=()=>{if(document.querySelector('meta[name=viewport i]'))return;
const m=document.createElement('meta');m.name='viewport';m.content='width=device-width, initial-scale=1';(document.head||document.documentElement).prepend(m)};
if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',add,{once:true});else add()})()"""

private const val WIDE = """(()=>{if(top!==self)return;const W='width=1100,minimum-scale=0.1',all=document.getElementsByTagName('meta');
const fix=()=>{for(const m of all)if((m.name||'').toLowerCase()==='viewport'&&m.content!==W)m.content=W};
new MutationObserver(fix).observe(document,{childList:true,subtree:true,attributes:true,attributeFilter:['content']});fix()})()"""

private const val CONSOLE = """(()=>{if(console.__arcade)return;Object.defineProperty(console,'__arcade',{value:1});
const W=x=>{if(x===null||typeof x!=='object')return String(x);if(x instanceof Error)return String(x.stack||x);if(x instanceof Node)return (x.outerHTML||x.nodeName).slice(0,1000);const s=new WeakSet();
try{return JSON.stringify(x,(k,v)=>{if(typeof v==='bigint')return v+'n';if(v&&typeof v==='object'){if(s.has(v))return '(again)';s.add(v)}return v},1).slice(0,3500)}catch(e){return String(x)}};
for(const k of ['log','info','warn','error','debug']){const was=console[k].bind(console);
console[k]=(...a)=>{const at=((new Error().stack||'').split('\n')[2]||'').trim().replace(/^at /,'');was(a.map(W).join(' ')+'\u0001'+at)}}})()"""
