// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.nectarlink.android.R
import java.util.concurrent.ConcurrentHashMap

/**
 * With "Ask before sharing my screen" on for a PC, an app it wants in a window waits here for
 * a tap, as its request for the whole screen does. One yes covers that PC's windows until the
 * last of them closes.
 */
internal object AppWindowRequests {
    private const val CHANNEL = "mirror_requests"
    private const val TAG = "app_window"
    private const val EXTRA_PC = "pc"
    private const val EXTRA_SESSION = "session"
    /** A PC gives an app window 15 s to show something; a yes after this would open nothing. */
    private const val TIMEOUT_MS = 13_000L

    private class Waiting(val pcId: String, val session: UInt, val open: () -> Unit)

    private val waiting = ConcurrentHashMap<String, Waiting>()

    /** Asks for [app] in a window on [pcId]; [open] runs on a yes. False if it can't ask. */
    @SuppressLint("MissingPermission") // Without notifications it fails, and the caller is told.
    fun ask(context: Context, pcId: String, session: UInt, pcName: String, app: String, open: () -> Unit): Boolean {
        val manager = NotificationManagerCompat.from(context)
        if (!manager.areNotificationsEnabled()) return false
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_mirror_requests), NotificationManager.IMPORTANCE_HIGH),
        )
        val name = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val yes = PendingIntent.getBroadcast(
            context,
            pcId.hashCode(),
            Intent(context, OpenReceiver::class.java).putExtra(EXTRA_PC, pcId).putExtra(EXTRA_SESSION, session.toLong()),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.app_window_ask_title, name, app))
            .setContentText(context.getString(R.string.app_window_ask_text))
            .setContentIntent(yes)
            .addAction(0, context.getString(R.string.action_allow), yes)
            .setTimeoutAfter(TIMEOUT_MS)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .build()
        waiting[pcId] = Waiting(pcId, session, open)
        return runCatching { manager.notify(TAG, pcId.hashCode(), notification) }
            .onFailure { waiting.remove(pcId) }
            .isSuccess
    }

    /** The PC gave up on [session], or left. */
    fun forget(context: Context, pcId: String, session: UInt) {
        val asked = waiting[pcId]?.takeIf { it.session == session } ?: return
        if (waiting.remove(pcId, asked)) NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode())
    }

    class OpenReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            // It stays, for the owner's own tap.
            if (PcInput.answeredByPc(context)) return
            val pc = intent.getStringExtra(EXTRA_PC) ?: return
            val session = intent.getLongExtra(EXTRA_SESSION, -1).toUInt()
            NotificationManagerCompat.from(context).cancel(TAG, pc.hashCode())
            val asked = waiting[pc]?.takeIf { it.session == session } ?: return
            if (!waiting.remove(pc, asked)) return
            // The helper answers over a socket: off the main thread.
            Thread({ asked.open() }, "app-window-open").start()
        }
    }
}
