package com.arcade.browser

import org.json.JSONObject
import java.nio.ByteBuffer

/** The engine (Rust: src-tauri/src, phone.rs). Every call may take a while: never on the main thread. */
object Engine {
    interface Host {
        fun emit(event: String, payload: String)
        fun eval(label: String, js: String)
    }

    init {
        System.loadLibrary("arcade_browser_lib")
    }

    @JvmStatic external fun start(dir: String, downloads: String, host: Host)
    @JvmStatic external fun call(cmd: String, args: String): String
    @JvmStatic external fun tab(what: String, label: String, url: String)
    @JvmStatic external fun status(): String
    @JvmStatic private external fun serve(label: String, method: String, url: String, headers: String, body: ByteArray?): ByteArray

    class Answer(val status: Int, val headers: Map<String, String>, val body: ByteArray, val from: Int) {
        fun header(name: String) = headers.entries.firstOrNull { it.key.equals(name, true) }?.value
        fun stream() = java.io.ByteArrayInputStream(body, from, body.size - from)
        fun bytes() = body.copyOfRange(from, body.size)
    }

    fun ask(label: String, method: String, url: String, headers: Map<String, String>, body: ByteArray? = null): Answer {
        val raw = serve(label, method, url, JSONObject(headers).toString(), body)
        val n = ByteBuffer.wrap(raw, 0, 4).int
        val head = JSONObject(String(raw, 4, n))
        val list = head.getJSONArray("headers")
        val h = LinkedHashMap<String, String>()
        for (i in 0 until list.length()) {
            val k = list.getJSONArray(i).getString(0)
            val v = list.getJSONArray(i).getString(1)
            h[k] = h[k]?.let { "$it, $v" } ?: v
        }
        return Answer(head.getInt("status"), h, raw, 4 + n)
    }
}
