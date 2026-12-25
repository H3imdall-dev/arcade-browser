package com.arcade.browser

import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import java.io.File
import java.io.InputStream

/** Files into the phone's Downloads. */
object Files {
    fun clean(name: String): String =
        name.substringAfterLast('/').replace(Regex("[\\\\:*?\"<>|\\p{Cntrl}]"), "_").trim('.', ' ').take(120).ifEmpty { "file" }

    /** Its name there. */
    fun keep(c: Context, name: String, type: String, from: InputStream): String {
        val n = clean(name)
        from.use { input ->
            if (Build.VERSION.SDK_INT >= 29) {
                val v = ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, n)
                    put(MediaStore.Downloads.MIME_TYPE, type)
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
                val at = c.contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v) ?: error("Downloads can't be written")
                c.contentResolver.openOutputStream(at)!!.use { input.copyTo(it) }
                c.contentResolver.update(at, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
                return "Downloads/$n"
            }
            // (Before Android 10: the app's own downloads folder, which needs no permission.)
            val f = File(c.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS), n)
            f.outputStream().use { input.copyTo(it) }
            return f.path
        }
    }
}
