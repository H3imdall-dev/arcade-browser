package com.arcade.browser

import android.annotation.SuppressLint
import android.app.Activity
import android.app.DownloadManager
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.print.PrintManager
import android.provider.Settings
import android.util.Base64
import android.view.MotionEvent
import android.view.PixelCopy
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.TextView
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import java.io.ByteArrayOutputStream

/**
 * The window: the frame (a page of ours, phone-ui and ui, see-through where the tab's page is) over the tabs' pages.
 * Only the frame is given the engine and the window's own commands.
 */
class Main : Activity() {
    lateinit var app: App
    lateinit var tabs: Tabs
    /** Where the tabs' pages are: between the frame's two bars. */
    lateinit var hole: FrameLayout
    private lateinit var root: FrameLayout
    private var chrome: WebView? = null
    var seen = false
        private set
    /** The frame has something open over the page: every touch is its own. */
    private var over = true
    private var ready = false
    private val bio by lazy { Bio(applicationContext) }
    private val later = ArrayList<String>()
    private var pick: ValueCallback<Array<Uri>>? = null
    private var opened: ((Uri?) -> Unit)? = null
    private var folder: ((Uri?) -> Unit)? = null
    private var fullView: View? = null
    private var fullDone: WebChromeClient.CustomViewCallback? = null
    private class Load(val tab: String, val url: String, val name: String)
    private val loads = HashMap<Long, Load>()

    override fun onCreate(b: Bundle?) {
        super.onCreate(null)
        app = application as App
        app.window = this
        WebView.setWebContentsDebuggingEnabled(BuildConfig.DEBUG)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        root = FrameLayout(this).apply { setBackgroundColor(getColor(R.color.back)) }
        hole = FrameLayout(this)
        root.addView(hole, FrameLayout.LayoutParams(-1, -1))
        setContentView(root)
        ViewCompat.setOnApplyWindowInsetsListener(root) { v, i ->
            val bars = i.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            val keys = i.getInsets(WindowInsetsCompat.Type.ime())
            if (fullView != null) v.setPadding(0, 0, 0, 0) else v.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, keys.bottom))
            tell("phone-keys", (keys.bottom > bars.bottom).toString())
            WindowInsetsCompat.CONSUMED
        }
        ContextCompat.registerReceiver(this, downloaded, IntentFilter(DownloadManager.ACTION_DOWNLOAD_COMPLETE), ContextCompat.RECEIVER_EXPORTED)
        tabs = Tabs(this)
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER) || !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
            setContentView(TextView(this).apply {
                setPadding(60, 240, 60, 60)
                textSize = 18f
                text = "Arcade Browser needs a newer “Android System WebView”. Update it in the Play Store, then open this again."
            })
            return
        }
        tabs.forget()
        frame()
        visit(intent)
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 1)
        }
    }

    // ---- the frame

    /** Touches that start on the page shown through it are the page's. */
    private inner class Glass : WebView(this@Main) {
        private var mine = true

        @SuppressLint("ClickableViewAccessibility")
        override fun onTouchEvent(e: MotionEvent): Boolean {
            if (e.actionMasked == MotionEvent.ACTION_DOWN) mine = over || tabs.front == null || e.y < hole.top - root.paddingTop || e.y >= hole.bottom - root.paddingTop
            return mine && super.onTouchEvent(e)
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun frame() {
        ready = false
        val c = Glass()
        chrome = c
        c.setBackgroundColor(Color.TRANSPARENT)
        c.isVerticalScrollBarEnabled = false
        c.overScrollMode = View.OVER_SCROLL_NEVER
        c.settings.apply {
            javaScriptEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            setSupportZoom(false)
            textZoom = 100
            setGeolocationEnabled(false)
        }
        WebViewCompat.addWebMessageListener(c, "__frame", setOf(Pages.FRAME)) { _, m, _, main, reply -> if (main) command(JSONObject(m.data ?: "{}"), reply) }
        c.webViewClient = object : WebViewClient() {
            override fun shouldInterceptRequest(v: WebView, r: WebResourceRequest): WebResourceResponse? = when (r.url.host) {
                "frame.localhost" -> Pages.frame(app, r.url)
                Pages.WEB3 -> runCatching { Pages.web3(app, "chrome", r) }.getOrElse { Pages.plain(502, "Error") }
                Pages.WALLET -> Pages.plain(404, "Not found")
                else -> null
            }

            // The frame never goes anywhere.
            override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest) = true

            override fun onRenderProcessGone(v: WebView, d: RenderProcessGoneDetail): Boolean {
                root.removeView(v)
                v.destroy()
                tabs.closeAll()
                frame()
                return true
            }
        }
        c.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(v: WebView, cb: ValueCallback<Array<Uri>>, p: FileChooserParams) = choose(cb, p)

            // The camera, for scanning a QR code into an address box (phone-ui/scan.js): only the browser's own screen
            // gets it, never a page, and Android asks the user the first time.
            override fun onPermissionRequest(r: PermissionRequest) {
                if (r.origin.host != "frame.localhost" || PermissionRequest.RESOURCE_VIDEO_CAPTURE !in r.resources) return r.deny()
                if (checkSelfPermission(android.Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) return r.grant(arrayOf(PermissionRequest.RESOURCE_VIDEO_CAPTURE))
                camAsk?.deny()
                camAsk = r
                requestPermissions(arrayOf(android.Manifest.permission.CAMERA), CAMERA_ASK)
            }
        }
        root.addView(c, FrameLayout.LayoutParams(-1, -1))
        c.loadUrl("${Pages.FRAME}/phone.html")
    }

    /** News for the frame (kept until it is there to hear it). */
    fun tell(event: String, payload: String) {
        val js = "__ev(${JSONObject.quote(event)},$payload)"
        if (ready) chrome?.evaluateJavascript(js, null) else if (event != "phone-progress") later.add(js)
    }

    fun say(t: String) = tell("say", JSONObject.quote(t))

    /** The frame's camera ask, waiting for the user's answer to Android's question. */
    private var camAsk: PermissionRequest? = null

    @Deprecated("Deprecated in Java")
    override fun onRequestPermissionsResult(code: Int, perms: Array<String>, results: IntArray) {
        super.onRequestPermissionsResult(code, perms, results)
        if (code != CAMERA_ASK) return
        val r = camAsk ?: return
        camAsk = null
        if (results.firstOrNull() == PackageManager.PERMISSION_GRANTED) r.grant(arrayOf(PermissionRequest.RESOURCE_VIDEO_CAPTURE)) else r.deny()
    }

    private fun command(m: JSONObject, reply: JavaScriptReplyProxy) {
        val id = m.optInt("id")
        val cmd = m.optString("cmd")
        val a = m.optJSONObject("args") ?: JSONObject()
        fun answer(v: JSONObject) {
            app.main.post { runCatching { reply.postMessage(v.put("id", id).toString()) } }
        }
        fun ok(v: Any? = null) = answer(JSONObject().put("ok", v ?: JSONObject.NULL))
        if (cmd !in OWN) {
            app.pool.execute {
                val r = Engine.call(cmd, a.toString())
                // Another wallet or password, or none: what quick unlock kept is of no use.
                if ((cmd == "wallet_import" || cmd == "wallet_forget") && !JSONObject(r).has("err")) app.main.post { bio.clear() }
                // (The engine's words go straight through.)
                app.main.post { runCatching { reply.postMessage("{\"id\":$id,${r.substring(1)}") } }
            }
            return
        }
        runCatching {
            when (cmd) {
                "phone_ready" -> {
                    ready = true
                    later.forEach { chrome?.evaluateJavascript(it, null) }
                    later.clear()
                    ok()
                }
                "phone_over" -> {
                    over = a.getBoolean("on")
                    ok()
                }
                // While a page is full screen: the frame over it (on) for a wallet request, gone again (off) once answered.
                "phone_fullask" -> {
                    val on = a.getBoolean("on") && fullView != null
                    fullAsk = on
                    chrome?.let {
                        if (on) {
                            it.visibility = View.VISIBLE
                            it.bringToFront()
                        } else if (fullView != null) it.visibility = View.GONE
                    }
                    ok(on)
                }
                "phone_bars" -> {
                    root.setBackgroundColor(Color.parseColor(a.getString("color")))
                    WindowInsetsControllerCompat(window, root).apply {
                        isAppearanceLightStatusBars = a.getBoolean("light")
                        isAppearanceLightNavigationBars = a.getBoolean("light")
                    }
                    ok()
                }
                // While the wallet's words are on screen: no pictures of it, by anyone.
                "phone_secret" -> {
                    if (a.getBoolean("on")) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE) else window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                    ok()
                }
                "phone_shot" -> {
                    val tab = a.optString("tab")
                    if (tab.isNotEmpty() && tab != tabs.front) tabs.picture(tab) { jpeg(it) { p -> ok(p) } } else shot(a.optBoolean("start")) { ok(it) }
                }
                "phone_copy" -> {
                    getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("", a.getString("text")))
                    ok()
                }
                "phone_share" -> {
                    startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, a.getString("text")), null))
                    ok()
                }
                // An update the engine downloaded and checked (update.rs), handed to Android's installer: {path}. The first
                // time, Android asks to allow installing apps from this browser; Update is pressed again after.
                "phone_install" -> {
                    val dir = java.io.File(filesDir, "browser/update").canonicalFile
                    val f = java.io.File(a.getString("path")).canonicalFile
                    if (f.parentFile != dir || !f.name.endsWith(".apk") || !f.isFile) error("not an update")
                    if (Build.VERSION.SDK_INT >= 26 && !packageManager.canRequestPackageInstalls()) {
                        startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName")))
                        ok("allow")
                    } else {
                        val u = FileProvider.getUriForFile(this, "com.arcade.browser.update", f)
                        startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(u, "application/vnd.android.package-archive").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
                        ok("installer")
                    }
                }
                "phone_downloads" -> {
                    startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
                    ok()
                }
                "phone_picture" -> {
                    tabs.savePicture(a.getString("tab"), a.getString("url"))
                    ok()
                }
                "phone_battery" -> {
                    val free = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)
                    if (a.optBoolean("ask") && !free) battery()
                    ok(free)
                }
                // Quick unlock (Bio.kt): {can, on, pin}.
                "phone_bio" -> ok(JSONObject().put("can", bio.can()).put("on", bio.on()).put("pin", bio.pin))
                "phone_bio_off" -> {
                    bio.clear()
                    ok()
                }
                "phone_bio_set" -> {
                    val p = a.getString("password")
                    app.pool.execute {
                        val r = JSONObject(Engine.call("wallet_unlock", JSONObject().put("password", p).toString()))
                        app.main.post {
                            if (r.has("err")) answer(JSONObject().put("err", r.getString("err")))
                            else bio.keep(this, p) { e -> if (e == null) ok() else answer(JSONObject().put("err", e)) }
                        }
                    }
                }
                "phone_bio_unlock" -> bio.open(this) { p, e ->
                    if (p == null) answer(JSONObject().put("err", e ?: ""))
                    else app.pool.execute {
                        val r = JSONObject(Engine.call("wallet_unlock", JSONObject().put("password", p).toString()))
                        app.main.post { if (r.has("err")) answer(JSONObject().put("err", r.getString("err"))) else ok() }
                    }
                }
                "default_browser" -> {
                    // (Android 10 and later ask in a box of their own; before that, its settings page.)
                    val roles = if (Build.VERSION.SDK_INT >= 29) getSystemService(android.app.role.RoleManager::class.java) else null
                    val role = "android.app.role.BROWSER"
                    val held = if (Build.VERSION.SDK_INT >= 29 && roles?.isRoleAvailable(role) == true) roles.isRoleHeld(role)
                        else packageManager.resolveActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://example.com")).addCategory(Intent.CATEGORY_BROWSABLE), android.content.pm.PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName == packageName
                    if (a.optBoolean("ask") && !held) {
                        if (Build.VERSION.SDK_INT >= 29 && roles?.isRoleAvailable(role) == true) @Suppress("DEPRECATION") startActivityForResult(roles.createRequestRoleIntent(role), 77)
                        else startActivity(Intent(Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS))
                    }
                    ok(held)
                }
                "layout" -> {
                    val d = resources.displayMetrics.density
                    hole.layoutParams = FrameLayout.LayoutParams(-1, -1).apply {
                        topMargin = (a.getDouble("top") * d).toInt()
                        bottomMargin = (a.optDouble("bottom", 0.0) * d).toInt()
                    }
                    ok()
                }
                "tab_new" -> ok(tabs.open(a.getString("url"), a.optBoolean("private")))
                "tab_go" -> ok(tabs.go(a.getString("tab"), a.getString("url")).let { null })
                "tab_show" -> ok(tabs.show(a.getString("tab")).let { null })
                "tab_close" -> ok(tabs.close(a.getString("tab")).let { null })
                "tab_do" -> ok(tabs.act(a.getString("tab"), a.getString("what")).let { null })
                "tab_zoom" -> {
                    tabs.get(a.getString("tab"))?.settings?.textZoom = (a.getDouble("zoom") * 100).toInt()
                    ok()
                }
                "tab_find" -> {
                    find(a.getString("tab"), a.getString("text"), a.optBoolean("back"))
                    ok()
                }
                // The developer view (phone-ui/dev.js).
                "phone_js" -> tabs.run(a.getString("tab"), a.getString("code")) { ok(it) }
                "phone_logs" -> ok(tabs.logs(a.getString("tab"), a.optInt("from")))
                "phone_dev" -> ok(tabs.dev(a.getString("tab")).let { null })
                "open_file" -> {
                    opened = { ok(it?.toString()) }
                    startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), 8)
                }
                // Menu › Open as on-chain page (test): a folder, copied and served as a page on a chain (TestPages).
                "open_test_page" -> {
                    folder = { u ->
                        if (u == null) ok() else app.pool.execute {
                            val r = runCatching { TestPages.open(app, u) }.getOrElse { JSONObject().put("err", it.message ?: it.toString()).toString() }
                            app.main.post { runCatching { reply.postMessage("{\"id\":$id,${r.substring(1)}") } }
                        }
                    }
                    startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), 9)
                }
            }
        }.onFailure { answer(JSONObject().put("err", it.message ?: it.toString())) }
    }

    @SuppressLint("BatteryLife")
    private fun battery() = startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))

    private fun find(tab: String, text: String, back: Boolean) {
        val v = tabs.get(tab) ?: return
        when (text) {
            "" -> { v.clearMatches(); v.tag = null }
            v.tag -> v.findNext(!back)
            else -> { v.tag = text; v.findAllAsync(text) }
        }
    }

    /** A small picture of the page in front, for the tabs' cards. */
    private fun shot(start: Boolean, done: (String?) -> Unit) {
        if (tabs.shown == null && !start || hole.width < 10 || hole.height < 10 || !seen) return done(null)
        val at = IntArray(2)
        hole.getLocationInWindow(at)
        // (The card's shape: the top of the page.)
        val h = minOf(hole.height, hole.width * 5 / 4)
        val bmp = Bitmap.createBitmap(420, 420 * h / hole.width, Bitmap.Config.ARGB_8888)
        runCatching {
            PixelCopy.request(window, Rect(at[0], at[1], at[0] + hole.width, at[1] + h), bmp, { r ->
                jpeg(bmp.takeIf { r == PixelCopy.SUCCESS }, done)
            }, app.main)
        }.onFailure { done(null) }
    }

    private fun jpeg(bmp: Bitmap?, done: (String?) -> Unit) {
        if (bmp == null) return done(null)
        app.pool.execute {
            val o = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.JPEG, 72, o)
            done("data:image/jpeg;base64," + Base64.encodeToString(o.toByteArray(), Base64.NO_WRAP))
        }
    }

    // ---- the window

    override fun onStart() {
        super.onStart()
        seen = true
        app.background()
    }

    override fun onStop() {
        super.onStop()
        seen = false
        app.background()
        android.webkit.CookieManager.getInstance().flush()
    }

    override fun onNewIntent(i: Intent) {
        super.onNewIntent(i)
        visit(i)
    }

    /** A link from another app. */
    private fun visit(i: Intent?) {
        val u = i?.data ?: return
        if (i.action == Intent.ACTION_VIEW && (u.scheme == "http" || u.scheme == "https") && u.host?.endsWith(".localhost") != true) {
            tell("open-tab", JSONObject().put("url", u.toString()).toString())
        }
        i.data = null
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (fullView != null) return full(null, null)
        val c = chrome
        if (!ready || c == null) {
            moveTaskToBack(true)
            return
        }
        // The frame closes what it has open; else the page goes back; else the browser goes out of sight, still running.
        c.evaluateJavascript("phoneBack()") { r ->
            if (r != "true") {
                val v = tabs.shown
                if (v != null && v.canGoBack()) v.goBack() else moveTaskToBack(true)
            }
        }
    }

    override fun onDestroy() {
        runCatching { unregisterReceiver(downloaded) }
        pick?.onReceiveValue(null)
        tabs.closeAll()
        if (app.window === this) app.window = null
        chrome?.destroy()
        chrome = null
        ready = false
        super.onDestroy()
    }

    /** A film over the whole screen, or (null) back to the page. */
    fun full(v: View?, done: WebChromeClient.CustomViewCallback?) {
        fullView?.let {
            root.removeView(it)
            fullDone?.onCustomViewHidden()
        }
        fullView = v
        fullDone = done
        chrome?.visibility = if (v == null) View.VISIBLE else View.GONE
        hole.visibility = if (v == null) View.VISIBLE else View.INVISIBLE
        val c = WindowInsetsControllerCompat(window, root)
        c.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (v == null) {
            c.show(WindowInsetsCompat.Type.systemBars())
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
            v.setBackgroundColor(Color.BLACK)
            root.addView(v, ViewGroup.LayoutParams(-1, -1))
            c.hide(WindowInsetsCompat.Type.systemBars())
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
        ViewCompat.requestApplyInsets(root)
        fullAsk = false
        tell("phone-full", if (v == null) "false" else "true")
    }

    /** A wallet request while a page is full screen: the frame (see-through) comes back over it, showing only the request. */
    private var fullAsk = false

    fun print(v: WebView) {
        val name = v.title?.ifEmpty { null } ?: "page"
        getSystemService(PrintManager::class.java).print(name, v.createPrintDocumentAdapter(name), null)
    }

    // ---- files

    fun choose(cb: ValueCallback<Array<Uri>>, p: WebChromeClient.FileChooserParams): Boolean {
        pick?.onReceiveValue(null)
        pick = cb
        val i = p.createIntent()
        // (File endings, ".html" say, aren't kinds Android knows: everything is shown then.)
        val kinds = p.acceptTypes.flatMap { it.split(',') }.map { it.trim() }.filter { it.isNotEmpty() }
        if (kinds.size != 1 || kinds[0].startsWith(".")) {
            i.type = "*/*"
            if (kinds.isNotEmpty() && kinds.all { it.contains('/') }) i.putExtra(Intent.EXTRA_MIME_TYPES, kinds.toTypedArray())
        }
        if (p.mode == WebChromeClient.FileChooserParams.MODE_OPEN_MULTIPLE) i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        return runCatching {
            startActivityForResult(i, 7)
            true
        }.getOrElse {
            pick = null
            say("No app on this phone can pick a file")
            false
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(code: Int, result: Int, d: Intent?) {
        if (code == 7) {
            val many = d?.clipData?.let { c -> (0 until c.itemCount).map { c.getItemAt(it).uri } } ?: listOfNotNull(d?.data)
            // (Never a file of this app's own: the wallet is one.)
            pick?.onReceiveValue(if (result == RESULT_OK) many.filter { it?.scheme == "content" }.toTypedArray() else null)
            pick = null
        }
        if (code == 8) {
            opened?.invoke(d?.data?.takeIf { result == RESULT_OK && it.scheme == "content" })
            opened = null
        }
        if (code == 9) {
            folder?.invoke(d?.data?.takeIf { result == RESULT_OK && it.scheme == "content" })
            folder = null
        }
    }

    fun downloading(id: Long, tab: String, url: String, name: String) {
        loads[id] = Load(tab, url, name)
    }

    private val downloaded = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            val id = i.getLongExtra(DownloadManager.EXTRA_DOWNLOAD_ID, -1)
            val l = loads.remove(id) ?: return
            val good = getSystemService(DownloadManager::class.java).query(DownloadManager.Query().setFilterById(id))?.use {
                it.moveToFirst() && it.getInt(it.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS)) == DownloadManager.STATUS_SUCCESSFUL
            } ?: false
            tabs.got(l.tab, l.url, if (good) "Downloads/${l.name}" else l.name, if (good) "done" else "failed")
        }
    }

    companion object {
        /** The code of Android's camera question (onPermissionRequest). */
        const val CAMERA_ASK = 7
        /** The window's own commands; all others are the engine's. */
        val OWN = setOf("phone_ready", "phone_over", "phone_fullask", "phone_bars", "phone_secret", "phone_shot", "phone_copy", "phone_share", "phone_downloads", "phone_picture", "phone_battery", "phone_bio", "phone_bio_off", "phone_bio_set", "phone_bio_unlock", "default_browser", "layout", "tab_new", "tab_go", "tab_show", "tab_close", "tab_do", "tab_zoom", "tab_find", "open_file", "open_test_page", "phone_js", "phone_logs", "phone_dev", "phone_install")
    }
}
