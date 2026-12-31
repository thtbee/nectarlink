// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.annotation.StringRes
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.nectarlink.android.R
import app.nectarlink.android.mirror.MirrorRequests.addAnswers
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.notifications.questionUri
import app.nectarlink.android.ui.finishOverlay

/**
 * With "Ask before sharing my screen" on for a PC, an app it wants in a window waits here for
 * a tap, as its request for the whole screen does. One yes covers all of that PC's windows,
 * and the screen ([ScreenYes]), and an answer to either question settles both.
 */
internal object AppWindowRequests {
    private const val CHANNEL = "mirror_requests"
    private const val TAG = "app_window"
    private const val EXTRA_PC = "pc"
    private const val EXTRA_NAME = "pcName"
    private const val EXTRA_APP = "app"
    private const val EXTRA_ASKED_AT = "askedAt"

    /** A PC gives an app window 15 s to show something; a yes after this would open nothing. */
    internal const val TIMEOUT_MS = 13_000L

    /** A no that comes with the question: after the PC heard that its request arrived. */
    internal const val CANT_ASK_MS = 500L

    private fun questionOf(pcId: String) = "app $pcId"

    /** Why a window doesn't open when nobody here said yes or no to it, with what to do about it. */
    internal enum class Unasked(@StringRes val text: Int) {
        /** Nobody answered in time. */
        NO_ANSWER(R.string.app_window_no_answer),

        /** The question can't show. */
        CANT_ASK(R.string.app_window_cant_ask),
    }

    private class Waiting(val run: ULong?, val refused: (Unasked?) -> Unit, val open: (Int) -> Unit)

    /** What each PC waits for, by its sessions: several windows may ask at once. */
    private val waiting = HashMap<String, MutableMap<UInt, Waiting>>()
    private val main by lazy { Handler(Looper.getMainLooper()) }

    /**
     * Asks for [app] in a window on [pcId]; [open] runs on a yes, with the stops until then
     * ([ShareStops]), [refused] on a no, or with why nobody gave an answer. Right after a no
     * the PC gets that one again ([AskPause]). [run] is the window's number ([endedBy]).
     */
    @SuppressLint("MissingPermission") // [MirrorRequests.canNotify] looked.
    fun ask(
        context: Context,
        pcId: String,
        session: UInt,
        pcName: String,
        app: String,
        refused: (Unasked?) -> Unit,
        run: ULong? = null,
        open: (Int) -> Unit,
    ) {
        if (AskPause.holds(pcId)) {
            main.postDelayed({ refused(null) }, CANT_ASK_MS)
            return
        }
        val manager = NotificationManagerCompat.from(context)
        val canNotify = MirrorRequests.canNotify(context)
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_mirror_requests), NotificationManager.IMPORTANCE_HIGH),
        )
        val name = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val asked = Waiting(run, refused, open)
        synchronized(this) { waiting.getOrPut(pcId, ::HashMap)[session] = asked }
        val question = question(context, pcId, name, app)
        val posted = canNotify &&
            runCatching { manager.notify(TAG, pcId.hashCode(), notification(context, pcId, name, app, question)) }.isSuccess
        // With NectarLink on the screen the question comes up in it; soon after a no only where nothing else can show it.
        val opened = MirrorRequests.inForeground(context) && !(posted && AskPause.quiet(pcId)) &&
            runCatching { context.startActivity(question) }.isSuccess
        val (wait, why) = if (posted || opened) {
            TIMEOUT_MS to Unasked.NO_ANSWER
        } else {
            CANT_ASK_MS to Unasked.CANT_ASK
        }
        main.postDelayed({ if (take(pcId, session, asked)) refused(why) }, wait)
    }

    internal fun title(context: Context, pcName: String, app: String): String =
        context.getString(R.string.app_window_ask_title, pcName, app)

    private fun question(context: Context, pcId: String, pcName: String, app: String): Intent =
        Intent(context, AppWindowAskActivity::class.java)
            .setData(questionUri("app-window", pcId))
            .putExtra(EXTRA_PC, pcId)
            .putExtra(EXTRA_NAME, pcName)
            .putExtra(EXTRA_APP, app)
            .putExtra(EXTRA_ASKED_AT, SystemClock.elapsedRealtime())
            .addFlags(MirrorRequests.CONSENT_INTENT_FLAGS)

    private fun notification(context: Context, pcId: String, pcName: String, app: String, opened: Intent): Notification {
        val question = MirrorRequests.tapped(opened)
        return NotificationCompat.Builder(context, CHANNEL)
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
            .setTimeoutAfter(OpenQuestions.STAYS_MS)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .apply {
                val no = PendingIntent.getBroadcast(
                    context,
                    pcId.hashCode(),
                    Intent(context, NotNowReceiver::class.java).setData(questionUri("app-window", pcId)).putExtra(EXTRA_PC, pcId),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
                addAnswers(context, question, pcId.hashCode(), no)
            }
            .setGroup(ownGroup(TAG, pcId))
            .build()
    }

    @Synchronized
    private fun take(pcId: String, session: UInt, asked: Waiting): Boolean {
        val sessions = waiting[pcId] ?: return false
        if (!sessions.remove(session, asked)) return false
        if (sessions.isEmpty()) waiting -= pcId
        return true
    }

    @Synchronized
    private fun takeAll(pcId: String): List<Waiting> = waiting.remove(pcId)?.values?.toList().orEmpty()

    /** The PC gave up on [session], or left. With [run] not on one it asked for since ([endedBy]). */
    fun forget(context: Context, pcId: String, session: UInt, run: ULong? = null) {
        val last = synchronized(this) {
            val asked = waiting[pcId]?.get(session) ?: return
            if (!endedBy(asked.run, run)) return
            waiting[pcId]?.remove(session)
            waiting[pcId]?.isEmpty() == true && waiting.remove(pcId) != null
        }
        if (last) dismiss(context, pcId)
    }

    private fun dismiss(context: Context, pcId: String) {
        NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode())
        OpenQuestions.close(questionOf(pcId))
    }

    /** This phone's user said yes, or with [always] that [pcId] needn't ask any more. */
    internal fun allow(context: Context, pcId: String, pcName: String, always: Boolean) {
        if (always) MirrorAsk.set(context, pcId, false) else ScreenYes.give(pcId)
        AskPause.lift(pcId)
        val opens = openWaiting(context, pcId)
        val screen = MirrorRequests.dismiss(context, pcId)
        if (screen != null) {
            MirrorRequests.start(context, screen, pcName)
        } else if (!opens) {
            Toast.makeText(context.applicationContext, context.getString(R.string.app_window_allowed_late, pcName), Toast.LENGTH_LONG).show()
        }
    }

    /** Opens the windows [pcId] waits for, now that it may; whether there were any. */
    internal fun openWaiting(context: Context, pcId: String): Boolean {
        dismiss(context, pcId)
        val asked = takeAll(pcId)
        if (asked.isEmpty()) return false
        val stops = ShareStops.count(pcId, ScreenYes.Sight.APP_WINDOWS)
        // The helper answers over a socket: off the main thread.
        Thread({ asked.forEach { it.open(stops) } }, "app-window-open").start()
        return true
    }

    /** This phone's user said no, and with it to all [pcId] waits for. */
    internal fun refuse(context: Context, pcId: String) {
        AskPause.no(pcId)
        ScreenYes.takeBack(pcId)
        turnDown(context, pcId, null)
        MirrorRequests.dismiss(context, pcId)?.takeUnless { it.soundOnly }?.let { MirrorConsentActivity.onRefused(context, pcId) }
    }

    /** The windows [pcId] waits for don't open: a no, or [why] there was no answer to them. */
    internal fun turnDown(context: Context, pcId: String, why: Unasked?) {
        dismiss(context, pcId)
        takeAll(pcId).forEach { it.refused(why) }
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
            val askedAt = intent.getLongExtra(EXTRA_ASKED_AT, SystemClock.elapsedRealtime())
            fun yes(always: Boolean) {
                allow(this, pc, name, always)
                finishOverlay()
            }
            val answer = intent.action
            val answered = answer == MirrorRequests.ALLOW || answer == MirrorRequests.ALWAYS
            // The question stays up when it wasn't this phone's user who tapped.
            if (answered && PcInput.answeredByPc(this)) return finishOverlay()
            if (AskPause.answered(pc, askedAt) || !OpenQuestions.opened(questionOf(pc), this, askedAt)) return finishOverlay()
            if (answered) return yes(answer == MirrorRequests.ALWAYS)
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
            intent.getStringExtra(EXTRA_PC)?.let { OpenQuestions.gone(questionOf(it), this) }
            dialog?.dismiss()
            super.onDestroy()
        }
    }
}
