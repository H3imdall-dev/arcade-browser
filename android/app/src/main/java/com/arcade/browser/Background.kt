package com.arcade.browser

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.PowerManager
import org.json.JSONObject
import java.io.File

/**
 * Keeps the browser running when its window is closed: an inscription's pieces go on out, one block after another. A
 * notification shows how it stands. With "Run in background" off, it stays only while something is going out.
 */
class Background : Service() {
    private val app get() = application as App
    private var lock: PowerManager.WakeLock? = null
    private var shown = ""

    override fun onBind(i: Intent?) = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        if (i?.action == QUIT) {
            app.window?.finishAndRemoveTask()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            // (Pieces not sent yet are kept, and go out when the browser is opened again.)
            app.main.postDelayed({ android.os.Process.killProcess(android.os.Process.myPid()) }, 400)
            return START_NOT_STICKY
        }
        show("Arcade Browser is running", "Linking to the Arcade mesh…", 0, 0)
        app.main.removeCallbacks(look)
        app.main.post(look)
        return START_STICKY
    }

    private val look = object : Runnable {
        override fun run() {
            app.main.removeCallbacks(this)
            app.pool.execute {
                val s = app.status()
                app.main.post { drawn(s) }
            }
            app.main.postDelayed(this, if (app.window?.seen == true) 5000 else 15000)
        }
    }

    private fun drawn(s: JSONObject) {
        val active = s.optInt("active")
        if (active == 0 && !s.optBoolean("background", true) && app.window?.seen != true) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            return stopSelf()
        }
        hold(active > 0)
        show(if (active > 0) "Inscribing" else "Arcade Browser is running", if (active > 0) s.optString("jobs") else s.optString("mesh"), 0, 0)
    }

    /** The phone's processor kept awake while pieces go out, and no longer. */
    private fun hold(on: Boolean) {
        if (on) {
            val l = lock ?: getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "arcade:inscribing").apply { setReferenceCounted(false) }.also { lock = it }
            l.acquire(2 * 60_000L)
        } else {
            lock?.let { if (it.isHeld) it.release() }
        }
    }

    private fun show(title: String, text: String, done: Int, of: Int) {
        if (shown == title + text) return
        shown = title + text
        channels(this)
        val quit = PendingIntent.getService(this, 1, Intent(this, Background::class.java).setAction(QUIT), PendingIntent.FLAG_IMMUTABLE)
        val n = Notification.Builder(this, "running")
            .setSmallIcon(R.drawable.ic_note).setColor(0xFFFFC42E.toInt())
            .setContentTitle(title).setContentText(text).setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open(this)).setOngoing(true).setShowWhen(false)
            .addAction(Notification.Action.Builder(null, "Quit", quit).build())
        if (of > 0) n.setProgress(of, done, false)
        if (Build.VERSION.SDK_INT >= 34) startForeground(1, n.build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE) else startForeground(1, n.build())
    }

    override fun onDestroy() {
        app.main.removeCallbacks(look)
        hold(false)
        super.onDestroy()
    }

    companion object {
        const val QUIT = "quit"

        fun channels(c: Context) {
            val m = c.getSystemService(NotificationManager::class.java)
            m.createNotificationChannel(NotificationChannel("running", "Running in background", NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) })
            m.createNotificationChannel(NotificationChannel("done", "Inscriptions", NotificationManager.IMPORTANCE_DEFAULT))
        }

        fun open(c: Context): PendingIntent =
            PendingIntent.getActivity(c, 0, Intent(c, Main::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

        /** A job finished or needs a look, with the window out of sight. */
        fun told(c: Context, j: JSONObject, seen: Boolean) {
            if (seen) return
            channels(c)
            val ok = j.optString("state") == "confirmed"
            val n = Notification.Builder(c, "done").setSmallIcon(R.drawable.ic_note).setColor(0xFFFFC42E.toInt())
                .setContentTitle(if (!ok) "An inscription needs a look" else if (j.optBoolean("stopped")) "Stopped: the locked coins are back" else "Inscribed")
                .setContentText(j.optString("title")).setContentIntent(open(c)).setAutoCancel(true)
            runCatching { c.getSystemService(NotificationManager::class.java).notify(j.optString("id").hashCode() or 2, n.build()) }
        }
    }
}

/** The phone was restarted: inscriptions that were going out go on. */
class Boot : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        if (i.action != Intent.ACTION_BOOT_COMPLETED) return
        if (File(c.filesDir, "browser/jobs").list().isNullOrEmpty()) return
        (c.applicationContext as App).background()
    }
}
