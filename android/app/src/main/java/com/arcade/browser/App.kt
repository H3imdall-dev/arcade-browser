package com.arcade.browser

import android.app.Application
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger

/** The app: it keeps the engine, with the window open or not (Background keeps the app itself). */
class App : Application(), Engine.Host {
    val main = Handler(Looper.getMainLooper())
    /** What waits (the mesh, the wallet). */
    val pool: ExecutorService = AtomicInteger().let { n -> Executors.newCachedThreadPool { r -> Thread(null, r, "engine-${n.incrementAndGet()}", 4L shl 20) } }
    /** In the order given (which page each tab is on). */
    val line: ExecutorService = Executors.newSingleThreadExecutor()
    var window: Main? = null
    val saved by lazy { File(cacheDir, "saved") }

    override fun onCreate() {
        super.onCreate()
        saved.deleteRecursively()
        Engine.start(File(filesDir, "browser").path, saved.path, this)
        watchNetwork()
    }

    /** The relay (relay.rs) holds off on mobile data unless the user has unlimited data: tell the engine each time the
     *  network changes whether it is metered. */
    private fun watchNetwork() {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        val tell = { metered: Boolean -> runCatching { Engine.call("relay_net", JSONObject().put("metered", metered).toString()) } }
        tell(cm.isActiveNetworkMetered)
        runCatching {
            cm.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(n: Network, c: NetworkCapabilities) {
                    tell(!c.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED))
                }
                override fun onLost(n: Network) {
                    tell(cm.isActiveNetworkMetered)
                }
            })
        }
    }

    fun status(): JSONObject = runCatching { JSONObject(Engine.status()) }.getOrDefault(JSONObject())

    /** On while the window is open, and after while there is a reason to be (Background looks for itself). */
    fun background() {
        runCatching { startForegroundService(Intent(this, Background::class.java)) }
    }

    override fun emit(event: String, payload: String) {
        // A page saved by the engine goes where the phone keeps downloads.
        if (event == "saved") {
            val f = File(JSONObject(payload).getString("path"))
            val to = Files.keep(this, f.name, "text/html", f.inputStream())
            f.delete()
            return emitNow(event, JSONObject().put("path", to).toString())
        }
        if (event == "job") main.post { Background.told(this, JSONObject(payload), window?.seen == true) }
        emitNow(event, payload)
    }

    private fun emitNow(event: String, payload: String) {
        main.post { window?.tell(event, payload) }
    }

    override fun eval(label: String, js: String) {
        main.post { window?.tabs?.get(label)?.evaluateJavascript(js, null) }
    }
}
