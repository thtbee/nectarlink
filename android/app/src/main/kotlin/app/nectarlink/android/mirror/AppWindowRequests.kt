// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.nectarlink.android.R
import app.nectarlink.android.mirror.MirrorRequests.addAnswers
import app.nectarlink.android.ui.finishOverlay

/**
 * With "Ask before sharing my screen" on for a PC, an app it wants in a window waits here for
 * a tap, as its request for the whole screen does. One yes covers all of that PC's windows,
 * and the screen ([ScreenYes]).
 */
internal object AppWindowRequests {
    private const val CHANNEL = "mirror_requests"
    private const val TAG = "app_window"
    private const val EXTRA_PC = "pc"
    private const val EXTRA_NAME = "pcName"
    private const val EXTRA_APP = "app"

    /** A PC gives an app window 15 s to show something; a yes after this would open nothing. */
    internal const val TIMEOUT_MS = 13_000L

    /** The question stays longer, as the one for the screen does: a late yes is for the next try. */
    private const val QUESTION_MS = 2 * 60 * 1000L

    private class Waiting(val refused: (String?) -> Unit, val open: () -> Unit)

    /** What each PC waits for, by its sessions: several windows may ask at once. */
    private val waiting = HashMap<String, MutableMap<UInt, Waiting>>()
    private val main by lazy { Handler(Looper.getMainLooper()) }

    /**
     * Asks for [app] in a window on [pcId]; [open] runs on a yes, [refused] on a no, or with
     * what to do on the phone when nobody answered in time. False if it can't ask.
     */
    @SuppressLint("MissingPermission") // Without notifications it fails, and the caller is told.
    fun ask(
        context: Context,
        pcId: String,
        session: UInt,
        pcName: String,
        app: String,
        refused: (String?) -> Unit,
        open: () -> Unit,
    ): Boolean {
        val manager = NotificationManagerCompat.from(context)
        if (!manager.areNotificationsEnabled()) return false
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_mirror_requests), NotificationManager.IMPORTANCE_HIGH),
        )
        val name = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val asked = Waiting(refused, open)
        synchronized(this) { waiting.getOrPut(pcId, ::HashMap)[session] = asked }
        val question = question(context, pcId, name, app)
        val posted = runCatching { manager.notify(TAG, pcId.hashCode(), notification(context, pcId, name, app, question)) }.isSuccess
        if (!posted) {
            take(pcId, session, asked)
            return false
        }
        main.postDelayed({
            if (take(pcId, session, asked)) refused(context.getString(R.string.app_window_no_answer))
        }, TIMEOUT_MS)
        // With NectarLink on the screen the question comes up in it.
        if (MirrorRequests.inForeground(context)) {
            runCatching { context.startActivity(question) }
        }
        return true
    }

    internal fun title(context: Context, pcName: String, app: String): String =
        context.getString(R.string.app_window_ask_title, pcName, app)

    private fun question(context: Context, pcId: String, pcName: String, app: String): Intent =
        Intent(context, AppWindowAskActivity::class.java)
            .putExtra(EXTRA_PC, pcId)
            .putExtra(EXTRA_NAME, pcName)
            .putExtra(EXTRA_APP, app)
            .addFlags(MirrorRequests.CONSENT_INTENT_FLAGS)

    private fun notification(context: Context, pcId: String, pcName: String, app: String, question: Intent) =
        NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title(context, pcName, app))
            .setContentText(context.getString(R.string.mirror_request_text))
            .setStyle(NotificationCompat.BigTextStyle().bigText(context.getString(R.string.mirror_request_text)))
            .setContentIntent(
                PendingIntent.getActivity(
                    context,
                    pcId.hashCode(),
                    question,
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            )
            .setTimeoutAfter(QUESTION_MS)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .apply {
                val no = PendingIntent.getBroadcast(
                    context,
                    pcId.hashCode(),
                    Intent(context, NotNowReceiver::class.java).putExtra(EXTRA_PC, pcId),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
                addAnswers(context, question, pcId.hashCode(), no)
            }
            .build()

    @Synchronized
    private fun take(pcId: String, session: UInt, asked: Waiting): Boolean {
        val sessions = waiting[pcId] ?: return false
        if (!sessions.remove(session, asked)) return false
        if (sessions.isEmpty()) waiting -= pcId
        return true
    }

    @Synchronized
    private fun takeAll(pcId: String): List<Waiting> = waiting.remove(pcId)?.values?.toList().orEmpty()

    /** The PC gave up on [session], or left. */
    fun forget(context: Context, pcId: String, session: UInt) {
        val last = synchronized(this) {
            waiting[pcId]?.remove(session) ?: return
            waiting[pcId]?.isEmpty() == true && waiting.remove(pcId) != null
        }
        if (last) dismiss(context, pcId)
    }

    private fun dismiss(context: Context, pcId: String) = NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode())

    /** This phone's user said yes, or with [always] that [pcId] needn't ask any more. */
    internal fun allow(context: Context, pcId: String, pcName: String, always: Boolean) {
        dismiss(context, pcId)
        if (always) MirrorAsk.set(context, pcId, false) else ScreenYes.give(pcId)
        val asked = takeAll(pcId)
        if (asked.isEmpty()) {
            Toast.makeText(context.applicationContext, context.getString(R.string.app_window_allowed_late, pcName), Toast.LENGTH_LONG).show()
            return
        }
        // The helper answers over a socket: off the main thread.
        Thread({ asked.forEach { it.open() } }, "app-window-open").start()
    }

    internal fun refuse(context: Context, pcId: String) {
        dismiss(context, pcId)
        takeAll(pcId).forEach { it.refused(null) }
    }

    /** Not now, from the notification. */
    class NotNowReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            refuse(context, intent.getStringExtra(EXTRA_PC) ?: return)
        }
    }

    /** The question on the screen, or a yes from its notification. */
    class AppWindowAskActivity : ComponentActivity() {
        private var dialog: AlertDialog? = null

        override fun onCreate(savedInstanceState: Bundle?) {
            super.onCreate(savedInstanceState)
            val pc = intent.getStringExtra(EXTRA_PC) ?: return finishOverlay()
            val name = intent.getStringExtra(EXTRA_NAME).orEmpty()
            fun yes(always: Boolean) {
                allow(this, pc, name, always)
                finishOverlay()
            }
            val answer = intent.action
            if (answer == MirrorRequests.ALLOW || answer == MirrorRequests.ALWAYS) {
                // The question stays up when it wasn't this phone's user who tapped.
                if (PcInput.answeredByPc(this)) finishOverlay() else yes(answer == MirrorRequests.ALWAYS)
                return
            }
            dialog = MirrorRequests.askDialog(
                this,
                title(this, name, intent.getStringExtra(EXTRA_APP).orEmpty()),
                getString(R.string.mirror_request_text),
                always = { yes(true) },
                allow = { yes(false) },
                no = {
                    refuse(this, pc)
                    finishOverlay()
                },
            )
        }

        override fun onDestroy() {
            dialog?.dismiss()
            super.onDestroy()
        }
    }
}
