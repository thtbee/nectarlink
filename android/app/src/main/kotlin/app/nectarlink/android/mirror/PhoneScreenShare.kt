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
import android.os.Build
import android.os.PowerManager
import android.os.UserManager
import android.provider.Settings
import android.text.format.DateUtils
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.core.PhoneScreenAsk
import app.nectarlink.core.PhoneScreenLook
import app.nectarlink.core.PhoneScreenQuestion
import app.nectarlink.core.PhoneScreenStop
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.updateAndGet

/**
 * This phone's screen on another phone or tablet (#1775, docs/protocol/mirror.md §10), as the
 * phone that's shown: the question, and what is shared once someone here said yes to it.
 *
 * Apart from a PC's way ([MirrorRequests], [MirrorService]) on purpose. There, Elevated and
 * switches can start a screen without a tap; here nothing does. The core keeps count of the
 * question and ends the view when this phone is locked; this shows it to the user, during the
 * view and after it.
 */
object PhoneScreenShare {
    private const val ASK_CHANNEL = "phone_screen_asks"
    private const val SHOWN_CHANNEL = "phone_screen"
    private const val SEEN_CHANNEL = "phone_screen_seen"
    private const val ASK_TAG = "phone_screen"
    private const val ASK_ID = 1
    private const val SEEN_TAG = "phone_screen_seen"
    internal const val SHOWN_ID = 0x4E50
    private const val ACTION_NOT_NOW = "app.nectarlink.android.PHONE_SCREEN_NOT_NOW"
    private const val ACTION_STOP = "app.nectarlink.android.PHONE_SCREEN_STOP"
    private const val ACTION_AGAIN = "app.nectarlink.android.PHONE_SCREEN_AGAIN"
    private const val ACTION_NEVER = "app.nectarlink.android.PHONE_SCREEN_NEVER"
    private const val EXTRA_ASK = "ask"
    private const val EXTRA_PEER = "peer"
    private const val EXTRA_NOTE = "note"
    private const val PREFS = "phone_screen"
    /** How often a view that goes on is written down again. */
    private const val KEEP_EVERY_MS = 15_000L
    /** The longest part of a name the other device chose that a title takes. */
    private const val NAME_CHARS = 24

    /** [peerId], called [name], asks for this screen; [canUse]: to touch it too, as the question says. */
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

    /** At most one of the two: the question that waits, or what's shared [since] then, [sent] once its picture can go out. */
    @androidx.compose.runtime.Immutable
    data class State(val question: Question? = null, val shown: Question? = null, val since: Long = 0, val sent: Boolean = false)

    private val _state = MutableStateFlow(State())
    val state: StateFlow<State> = _state.asStateFlow()

    /** Whether [peerId] sees this phone's screen now. */
    fun shownTo(peerId: String): Boolean = _state.value.shown?.peerId == peerId

    /** Whether [peerId] may touch and type on this phone now: it sees the screen, and the question said so. */
    fun usedBy(peerId: String): Boolean = _state.value.shown?.let { it.peerId == peerId && it.canUse } == true

    /** The question [ask], while it waits for an answer. */
    fun question(ask: Long): Question? = _state.value.question?.takeIf { it.ask == ask }

    /** How this phone is now, for its screen on another one. The core asks twice a second. */
    fun look(context: Context): PhoneScreenLook {
        keep(context)
        return when {
            locked(context) -> PhoneScreenLook.LOCKED
            !canTell(context) -> PhoneScreenLook.NO_SIGN
            ViewerTouches.isOver() -> PhoneScreenLook.UNTOUCHED
            else -> PhoneScreenLook.READY
        }
    }

    /** Whether nobody can see or use this phone's screen here: it's locked, off, or another of its users has it. */
    fun locked(context: Context): Boolean {
        val keyguard = context.getSystemService(KeyguardManager::class.java) ?: return true
        val power = context.getSystemService(PowerManager::class.java) ?: return true
        return locked(keyguard.isKeyguardLocked, power.isInteractive, userInFront(context))
    }

    internal fun locked(keyguard: Boolean, interactive: Boolean, userInFront: Boolean): Boolean =
        keyguard || !interactive || !userInFront

    /** Whether the phone's user NectarLink runs for has the screen. Before Android 12, [PhoneScreenService] hears it. */
    private fun userInFront(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
            runCatching { context.getSystemService(UserManager::class.java).isUserForeground }.getOrDefault(false)

    /** Puts [asked]'s question up. Without notifications nobody could be told who sees the screen, so nobody is asked. */
    @SuppressLint("MissingPermission") // [canTell] asked for it.
    internal fun ask(
        context: Context,
        peerId: String,
        name: String,
        asked: PhoneScreenQuestion,
        canUse: Boolean,
        model: String? = null,
    ): PhoneScreenAsk {
        if (MirrorService.sharesScreenWith() != null) return PhoneScreenAsk.BUSY
        createChannels(context)
        if (!canTell(context)) return PhoneScreenAsk.CANT_ASK
        val question = Question(
            ask = asked.ask.toLong(),
            peerId = peerId,
            name = calledHere(name, model).ifEmpty { context.getString(R.string.phone_screen_a_device) },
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
        now.shown?.let {
            ViewerTouches.viewEnds()
            if (now.sent) tellAfter(context, it, ViewerTouches.used, now.since, clock())
            synchronized(kept) { prefs(context).edit().clear().apply() }
        }
    }

    /** The core stops: nothing asks or shows without it. */
    internal fun nodeStops(context: Context) {
        val now = _state.value
        (now.question ?: now.shown)?.let { over(context, it.ask) }
    }

    /** Someone said yes to [question] here and Android did too: it's shared from now on. */
    internal fun started(context: Context, question: Question) {
        _state.value = State(shown = question, since = clock())
        ViewerTouches.viewStarts(context)
        dismissQuestion(context)
    }

    /** The stream for the view [ask] is open: from here on the other device may have seen the screen. */
    internal fun sending(context: Context, ask: Long) {
        val now = _state.updateAndGet { if (it.shown?.ask == ask) it.copy(sent = true) else it }
        if (now.sent) keep(context, now = true)
    }

    /** Says that [seen] saw this screen, or [used] it, from [since] to [until], for whoever has the phone afterwards. */
    @SuppressLint("MissingPermission") // Without it there's the Timeline.
    private fun tellAfter(context: Context, seen: Question, used: Boolean, since: Long, until: Long) {
        createChannels(context)
        val note = seenNotification(context, seen, used, since, until)
        runCatching { NotificationManagerCompat.from(context).notify(SEEN_TAG, seenId(until), note) }
    }

    /** When the view was written down last, and whether as used. Its lock is for the file too. */
    private val kept = object {
        var at = 0L
        var used = false
    }

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /**
     * Writes down who sees this screen, for [tellMissed]: Android may end the app in the middle of
     * it, as with Stop in its list of running apps, and then nobody is left to say so afterwards.
     */
    private fun keep(context: Context, now: Boolean = false) = synchronized(kept) {
        val state = _state.value
        val shown = state.shown?.takeIf { state.sent } ?: return@synchronized
        val at = clock()
        val used = ViewerTouches.used
        if (!now && used == kept.used && at - kept.at in 0 until KEEP_EVERY_MS) return@synchronized
        kept.at = at
        kept.used = used
        prefs(context).edit()
            .putString("peer", shown.peerId)
            .putString("name", shown.name)
            .putBoolean("used", used)
            .putLong("since", state.since)
            .putLong("until", at)
            .apply()
    }

    /** NectarLink starts: says who saw this screen when Android ended the app during it. */
    internal fun tellMissed(context: Context) {
        val (seen, used, times) = synchronized(kept) {
            if (_state.value.shown != null) return
            val prefs = prefs(context)
            val peer = prefs.getString("peer", null) ?: return
            val seen = Question(0, peer, prefs.getString("name", null).orEmpty(), canUse = true, 0, 0, 0)
            val was = Triple(seen, prefs.getBoolean("used", false), prefs.getLong("since", 0) to prefs.getLong("until", 0))
            prefs.edit().clear().apply()
            was
        }
        tellAfter(context, seen, used, times.first, times.second)
    }

    /** NectarLink was quit: its notifications go, except who saw this screen. */
    internal fun clearOthers(manager: NotificationManager) {
        val there = runCatching { manager.activeNotifications.toList() }.getOrElse { return manager.cancelAll() }
        there.filter { it.tag != SEEN_TAG }.forEach { manager.cancel(it.tag, it.id) }
    }

    /** By when the view ended, so no note takes an earlier one's place, also after a restart. */
    private fun seenId(endedAt: Long): Int = (endedAt / 1000).toInt()

    /** Buzzes and comes up again: [question] still sees the screen. */
    @SuppressLint("MissingPermission") // The view ends without it.
    internal fun remind(context: Context, question: Question) {
        if (_state.value.shown?.ask != question.ask) return
        runCatching { NotificationManagerCompat.from(context).notify(SHOWN_ID, shownNotification(context, question, again = true)) }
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

    /** The time of day, for the note afterwards. Tests set their own. */
    internal var clock: () -> Long = System::currentTimeMillis

    /** What this asks of the core. */
    internal class Link(
        /** Whether someone's yes or no to a question counts. */
        val answer: suspend (ask: Long, yes: Boolean) -> Boolean,
        /** Ends a question or view, or (null) whichever there is. */
        val end: (ask: Long?, why: PhoneScreenStop) -> Unit,
        /** Turns off that a device may ask. */
        val never: (peerId: String) -> Unit = {},
    )

    /** The core, while the app has one. Tests put their own here. */
    internal var link: (Context) -> Link? = { context ->
        (context.applicationContext as? NectarlinkApplication)?.core?.let { core ->
            Link(core::phoneScreenAnswer, core::phoneScreenEnd) { core.setScreenAsksAllowed(it, false) }
        }
    }

    /** Whether the notifications would show: the question, who sees the screen, not silently, and afterwards who saw it. */
    internal fun canTell(context: Context): Boolean {
        if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return false
        val manager = context.getSystemService(NotificationManager::class.java) ?: return false
        // Not made yet: it will be as [createChannels] makes it.
        fun atLeast(channel: String, importance: Int) = (manager.getNotificationChannel(channel)?.importance ?: importance) >= importance
        return atLeast(ASK_CHANNEL, NotificationManager.IMPORTANCE_MIN) &&
            atLeast(SHOWN_CHANNEL, NotificationManager.IMPORTANCE_DEFAULT) &&
            atLeast(SEEN_CHANNEL, NotificationManager.IMPORTANCE_LOW)
    }

    /**
     * Whether the question offers to let NectarLink show over other apps, for the sign on the
     * screen itself: before Android 15, whose own sign is hard to miss, and where only that sign
     * would feel someone's touch here ([ViewerTouches]).
     */
    internal fun offersSign(context: Context, question: Question): Boolean = !Settings.canDrawOverlays(context) &&
        (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM || (BuildConfig.PLAY && question.canUse && !InputService.running))

    /** [name] as the other device chose it, cut short, with its [model]. */
    internal fun calledHere(name: String, model: String?): String {
        val short = cut(name)
        val what = model?.let(::cut)?.takeIf { it.isNotEmpty() && !short.contains(it, ignoreCase = true) } ?: return short
        return if (short.isEmpty()) what else "$short ($what)"
    }

    private fun cut(text: String): String {
        val whole = text.trim()
        if (whole.codePointCount(0, whole.length) <= NAME_CHARS) return whole
        return whole.substring(0, whole.offsetByCodePoints(0, NAME_CHARS)).trimEnd() + "…"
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
        manager.createNotificationChannel(
            NotificationChannel(SEEN_CHANNEL, context.getString(R.string.channel_phone_screen_seen), NotificationManager.IMPORTANCE_DEFAULT),
        )
    }

    internal fun title(context: Context, question: Question): String =
        context.getString(if (question.canUse) R.string.phone_screen_ask_use else R.string.phone_screen_ask_see, question.name)

    private fun askNotification(context: Context, question: Question): Notification {
        val text = context.getString(R.string.phone_screen_ask_text)
        fun open(allow: Boolean) = PendingIntent.getActivity(
            context,
            if (allow) 1 else 0,
            MirrorRequests.tapped(PhoneScreenAskActivity.intent(context, question.ask, allow)),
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
            .setGroup(ownGroup(ASK_TAG))
            .build()
    }

    /** Says who sees the screen, with Stop, for as long as it's shown. It comes up when it's new, and [again]. */
    internal fun shownNotification(context: Context, question: Question, again: Boolean = false): Notification =
        NotificationCompat.Builder(context, SHOWN_CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(shownTitle(context, question))
            .setContentText(context.getString(R.string.phone_screen_shown_text))
            .setContentIntent(opensNectarLink(context))
            .setOngoing(true)
            .setOnlyAlertOnce(!again)
            .setUsesChronometer(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            // Android 14 lets people swipe it away: it comes back.
            .setDeleteIntent(broadcast(context, ACTION_AGAIN, question.ask))
            .addAction(0, context.getString(R.string.action_stop), broadcast(context, ACTION_STOP, question.ask))
            .build()

    /** Stays once it's over: who, whether it only looked, and from when to when. */
    internal fun seenNotification(context: Context, seen: Question, used: Boolean, from: Long, to: Long): Notification {
        fun time(at: Long) = DateUtils.formatDateTime(context, at, DateUtils.FORMAT_SHOW_TIME)
        val never = PendingIntent.getBroadcast(
            context,
            seenId(to),
            Intent(context, Receiver::class.java).setAction(ACTION_NEVER).putExtra(EXTRA_NOTE, seenId(to)).putExtra(EXTRA_PEER, seen.peerId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(context, SEEN_CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(if (used) R.string.phone_screen_seen_use else R.string.phone_screen_seen_see, seen.name))
            .setContentText(context.getString(R.string.phone_screen_seen_text, time(from), time(to)))
            .setContentIntent(opensNectarLink(context))
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setAutoCancel(true)
            .addAction(0, context.getString(R.string.phone_screen_never), never)
            .build()
    }

    private fun opensNectarLink(context: Context): PendingIntent? =
        context.packageManager.getLaunchIntentForPackage(context.packageName)?.let {
            PendingIntent.getActivity(context, 0, it, PendingIntent.FLAG_IMMUTABLE)
        }

    internal fun shownTitle(context: Context, question: Question): String =
        context.getString(if (question.canUse) R.string.phone_screen_shown_use else R.string.phone_screen_shown_see, question.name)

    private fun broadcast(context: Context, action: String, ask: Long): PendingIntent = PendingIntent.getBroadcast(
        context,
        0,
        Intent(context, Receiver::class.java).setAction(action).putExtra(EXTRA_ASK, ask),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** Not now, Stop, the sign that was swiped away, and no more questions from a device. There is no Allow here: that needs [PhoneScreenAskActivity]. */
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
                ACTION_NEVER -> {
                    intent.getStringExtra(EXTRA_PEER)?.let { link(context)?.never?.invoke(it) }
                    NotificationManagerCompat.from(context).cancel(SEEN_TAG, intent.getIntExtra(EXTRA_NOTE, 0))
                }
                ACTION_AGAIN -> _state.value.shown?.takeIf { it.ask == ask }?.let { shown ->
                    runCatching { NotificationManagerCompat.from(context).notify(SHOWN_ID, shownNotification(context, shown)) }
                }
            }
        }
    }
}
