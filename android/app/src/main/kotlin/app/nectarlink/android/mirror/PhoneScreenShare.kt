// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.core.PhoneScreenAsk
import app.nectarlink.core.PhoneScreenQuestion
import app.nectarlink.core.PhoneScreenStop
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * This phone's screen on another phone or tablet (#1775, docs/protocol/mirror.md §10), as the
 * phone that's shown: the question, and what is shared once someone here said yes to it.
 *
 * Apart from a PC's way ([MirrorRequests], [MirrorService]) on purpose. There, Elevated and
 * switches can start a screen without a tap; here nothing does. The core keeps count of the
 * question and ends the view when this phone is locked; this shows it to the user.
 */
object PhoneScreenShare {
    private const val ASK_CHANNEL = "phone_screen_asks"
    private const val SHOWN_CHANNEL = "phone_screen"
    private const val ASK_TAG = "phone_screen"
    private const val ASK_ID = 1
    internal const val SHOWN_ID = 0x4E50
    private const val ACTION_NOT_NOW = "app.nectarlink.android.PHONE_SCREEN_NOT_NOW"
    private const val ACTION_STOP = "app.nectarlink.android.PHONE_SCREEN_STOP"
    private const val ACTION_AGAIN = "app.nectarlink.android.PHONE_SCREEN_AGAIN"
    private const val EXTRA_ASK = "ask"

    /** [peerId], called [name], asks for this screen; [canUse]: it could also touch it now. */
    @androidx.compose.runtime.Immutable
    data class Question(
        val ask: Long,
        val peerId: String,
        val name: String,
        val canUse: Boolean,
        val maxSize: Int,
        val fps: Int,
        val bitrate: Int,
    )

    /** At most one of the two: the question that waits, or what's shared. */
    @androidx.compose.runtime.Immutable
    data class State(val question: Question? = null, val shown: Question? = null)

    private val _state = MutableStateFlow(State())
    val state: StateFlow<State> = _state.asStateFlow()

    /** Whether [peerId] sees this phone's screen now. */
    fun shownTo(peerId: String): Boolean = _state.value.shown?.peerId == peerId

    /** The question [ask], while it waits for an answer. */
    fun question(ask: Long): Question? = _state.value.question?.takeIf { it.ask == ask }

    /** Whether nobody can see or use this phone's screen here: it's locked, or off. */
    fun locked(context: Context): Boolean {
        val keyguard = context.getSystemService(KeyguardManager::class.java) ?: return true
        val power = context.getSystemService(PowerManager::class.java) ?: return true
        return locked(keyguard.isKeyguardLocked, power.isInteractive)
    }

    internal fun locked(keyguard: Boolean, interactive: Boolean): Boolean = keyguard || !interactive

    /** Puts [asked]'s question up. Without notifications nobody could be told who sees the screen, so nobody is asked. */
    @SuppressLint("MissingPermission") // [canTell] asked for it.
    internal fun ask(context: Context, peerId: String, name: String, asked: PhoneScreenQuestion, canUse: Boolean): PhoneScreenAsk {
        if (MirrorService.sharesScreenWith() != null) return PhoneScreenAsk.BUSY
        createChannels(context)
        if (!canTell(context)) return PhoneScreenAsk.CANT_ASK
        val question = Question(
            ask = asked.ask.toLong(),
            peerId = peerId,
            name = name.ifEmpty { context.getString(R.string.phone_screen_a_device) },
            canUse = canUse,
            maxSize = asked.maxSize.toInt(),
            fps = asked.fps.toInt(),
            bitrate = asked.bitrate.toInt(),
        )
        _state.value = State(question = question)
        val posted = runCatching {
            NotificationManagerCompat.from(context).notify(ASK_TAG, ASK_ID, askNotification(context, question))
        }.isSuccess
        if (!posted) {
            _state.value = State()
            return PhoneScreenAsk.CANT_ASK
        }
        // With NectarLink on the screen the question comes up in it.
        if (MirrorRequests.inForeground(context)) {
            runCatching { context.startActivity(PhoneScreenAskActivity.intent(context, question.ask, allow = false)) }
        }
        return PhoneScreenAsk.ASKING
    }

    /** The question or view [ask] is over, whoever ended it. */
    internal fun over(context: Context, ask: Long) {
        val now = _state.value
        if (now.question?.ask != ask && now.shown?.ask != ask) return
        _state.value = State()
        dismissQuestion(context)
        PhoneScreenService.stop(ask)
    }

    /** The core stops: nothing asks or shows without it. */
    internal fun nodeStops(context: Context) {
        val now = _state.value
        (now.question ?: now.shown)?.let { over(context, it.ask) }
    }

    /** Someone said yes to [question] here and Android did too: it's shared from now on. */
    internal fun started(context: Context, question: Question) {
        _state.value = State(shown = question)
        dismissQuestion(context)
    }

    internal fun dismissQuestion(context: Context) =
        NotificationManagerCompat.from(context).cancel(ASK_TAG, ASK_ID)

    internal fun end(context: Context, ask: Long, why: PhoneScreenStop) {
        link(context)?.end?.invoke(ask, why)
    }

    /** Stops showing this screen, from here. */
    fun stop(context: Context) {
        link(context)?.end?.invoke(null, PhoneScreenStop.STOPPED)
    }

    /** What this asks of the core. */
    internal class Link(
        /** Whether someone's yes or no to a question counts. */
        val answer: suspend (ask: Long, yes: Boolean) -> Boolean,
        /** Ends a question or view, or (null) whichever there is. */
        val end: (ask: Long?, why: PhoneScreenStop) -> Unit,
    )

    /** The core, while the app has one. Tests put their own here. */
    internal var link: (Context) -> Link? = { context ->
        (context.applicationContext as? NectarlinkApplication)?.core?.let { Link(it::phoneScreenAnswer, it::phoneScreenEnd) }
    }

    /** Whether both notifications would show: the question, and who sees the screen. */
    internal fun canTell(context: Context): Boolean {
        if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return false
        val manager = context.getSystemService(NotificationManager::class.java) ?: return false
        return listOf(ASK_CHANNEL, SHOWN_CHANNEL).all {
            manager.getNotificationChannel(it)?.importance != NotificationManager.IMPORTANCE_NONE
        }
    }

    internal fun createChannels(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(
            NotificationChannel(ASK_CHANNEL, context.getString(R.string.channel_phone_screen_asks), NotificationManager.IMPORTANCE_HIGH),
        )
        manager.createNotificationChannel(
            // It comes up over the screen once and buzzes, without a sound: whoever holds the phone notices.
            NotificationChannel(SHOWN_CHANNEL, context.getString(R.string.channel_phone_screen), NotificationManager.IMPORTANCE_HIGH).apply {
                setSound(null, null)
                enableVibration(true)
            },
        )
    }

    internal fun title(context: Context, question: Question): String =
        context.getString(if (question.canUse) R.string.phone_screen_ask_use else R.string.phone_screen_ask_see, question.name)

    private fun askNotification(context: Context, question: Question): Notification {
        val text = context.getString(R.string.phone_screen_ask_text)
        fun open(allow: Boolean) = PendingIntent.getActivity(
            context,
            if (allow) 1 else 0,
            PhoneScreenAskActivity.intent(context, question.ask, allow),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(context, ASK_CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title(context, question))
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setContentIntent(open(allow = false))
            .setDeleteIntent(broadcast(context, ACTION_NOT_NOW, question.ask))
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            // Answered on this phone, not on a watch.
            .setLocalOnly(true)
            .addAction(
                NotificationCompat.Action.Builder(0, context.getString(R.string.action_allow), open(allow = true))
                    .setAuthenticationRequired(true).build(),
            )
            .addAction(0, context.getString(R.string.action_not_now), broadcast(context, ACTION_NOT_NOW, question.ask))
            .build()
    }

    /** Says who sees the screen, with Stop, for as long as it's shown. */
    internal fun shownNotification(context: Context, question: Question): Notification =
        NotificationCompat.Builder(context, SHOWN_CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(shownTitle(context, question))
            .setContentText(context.getString(R.string.phone_screen_shown_text))
            .setContentIntent(
                context.packageManager.getLaunchIntentForPackage(context.packageName)?.let {
                    PendingIntent.getActivity(context, 0, it, PendingIntent.FLAG_IMMUTABLE)
                },
            )
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setUsesChronometer(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            // Android 14 lets people swipe it away: it comes back.
            .setDeleteIntent(broadcast(context, ACTION_AGAIN, question.ask))
            .addAction(0, context.getString(R.string.action_stop), broadcast(context, ACTION_STOP, question.ask))
            .build()

    internal fun shownTitle(context: Context, question: Question): String =
        context.getString(if (question.canUse) R.string.phone_screen_shown_use else R.string.phone_screen_shown_see, question.name)

    private fun broadcast(context: Context, action: String, ask: Long): PendingIntent = PendingIntent.getBroadcast(
        context,
        0,
        Intent(context, Receiver::class.java).setAction(action).putExtra(EXTRA_ASK, ask),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** Not now, Stop, and the sign that was swiped away. There is no Allow here: that needs [PhoneScreenAskActivity]. */
    class Receiver : BroadcastReceiver() {
        @SuppressLint("MissingPermission") // Without it nothing is shown, and this isn't sent.
        override fun onReceive(context: Context, intent: Intent) {
            val ask = intent.getLongExtra(EXTRA_ASK, -1)
            when (intent.action) {
                ACTION_NOT_NOW -> if (question(ask) != null) {
                    dismissQuestion(context)
                    end(context, ask, PhoneScreenStop.REFUSED)
                }
                ACTION_STOP -> end(context, ask, PhoneScreenStop.STOPPED)
                ACTION_AGAIN -> _state.value.shown?.takeIf { it.ask == ask }?.let { shown ->
                    runCatching { NotificationManagerCompat.from(context).notify(SHOWN_ID, shownNotification(context, shown)) }
                }
            }
        }
    }
}
