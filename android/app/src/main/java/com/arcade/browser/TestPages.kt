package com.arcade.browser

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ConcurrentHashMap

/**
 * Menu › Open as on-chain page (test), on the phone: a folder the user picks (the system's folder picker, which gives this
 * app that folder only) is copied into the app's cache and served by the engine as the computer's are (testpage.rs:
 * /_test/<token>/<file>, sandboxed as a page on a chain, with the wallet). Each time the page itself is loaded again the
 * folder is copied afresh, so an edit shows on reload. The copies are dropped when the next session opens one.
 */
object TestPages {
    private class Opened(val tree: Uri, val dir: File)

    private val open = ConcurrentHashMap<String, Opened>()
    private const val MOST_FILES = 3000
    private const val MOST_BYTES = 200L shl 20
    private const val DEEPEST = 8

    /** Copies the folder and opens its page: the engine's answer ({"ok": url} or {"err": why}). */
    fun open(c: Context, tree: Uri): String {
        val root = File(c.cacheDir, "testpages")
        if (open.isEmpty()) root.deleteRecursively()
        val name = Files.clean(DocumentsContract.getTreeDocumentId(tree).substringAfterLast('/').substringAfterLast(':')).ifEmpty { "page" }
        val dir = File(File(root, System.nanoTime().toString()), name)
        copy(c, tree, dir)
        val page = File(dir, "index.html").takeIf { it.isFile }
            ?: dir.listFiles()?.filter { it.isFile && Regex("(?i).*\\.html?$").matches(it.name) }?.minByOrNull { it.name }
            ?: return JSONObject().put("err", "That folder has no .html page in it.").toString()
        val r = Engine.call("test_page_open", JSONObject().put("path", page.path).toString())
        val url = runCatching { JSONObject(r).getString("ok") }.getOrNull()
        url?.let { Regex("/_test/([0-9a-f]+)/").find(it)?.groupValues?.get(1) }?.let { open[it] = Opened(tree, dir) }
        return r
    }

    /** Before the page at `path` (/_test/<token>/…) is loaded again: its folder as it is now. */
    fun refresh(c: Context, path: String) {
        val token = path.removePrefix("/_test/").substringBefore('/')
        val o = open[token] ?: return
        synchronized(o) { runCatching { copy(c, o.tree, o.dir) } }
    }

    private fun copy(c: Context, tree: Uri, dir: File) {
        dir.deleteRecursively()
        dir.mkdirs()
        val seen = intArrayOf(0)
        val bytes = longArrayOf(0)
        walk(c, tree, DocumentsContract.getTreeDocumentId(tree), dir, 0, seen, bytes)
    }

    private fun walk(c: Context, tree: Uri, doc: String, to: File, depth: Int, seen: IntArray, bytes: LongArray) {
        if (depth > DEEPEST) return
        val kids = DocumentsContract.buildChildDocumentsUriUsingTree(tree, doc)
        val cols = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE)
        c.contentResolver.query(kids, cols, null, null, null)?.use { q ->
            while (q.moveToNext()) {
                val id = q.getString(0) ?: continue
                val raw = q.getString(1) ?: continue
                // (Hidden files and a project's packages are no part of a page.)
                if (raw.startsWith(".") || raw == "node_modules") continue
                val name = Files.clean(raw)
                if (q.getString(2) == Document.MIME_TYPE_DIR) {
                    walk(c, tree, id, File(to, name), depth + 1, seen, bytes)
                    continue
                }
                if (++seen[0] > MOST_FILES) error("That folder has more than $MOST_FILES files: pick the page's own folder.")
                to.mkdirs()
                val f = File(to, name)
                c.contentResolver.openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree, id))?.use { i -> f.outputStream().use { i.copyTo(it) } }
                bytes[0] += f.length()
                if (bytes[0] > MOST_BYTES) error("That folder holds more than 200 MB: pick the page's own folder.")
            }
        }
    }
}
