// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.AppOpsManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Process
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationManagerCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.calls.CallDnd
import app.nectarlink.android.diag.Crashes
import app.nectarlink.android.ui.Preferences

/**
 * Hands this phone's notifications to the core, which mirrors them to the
 * PCs the user allows (docs/protocol/notifications.md), and carries out
 * what a PC asks for: dismissing, replying, running actions.
 *
 * Runs only while the user has granted notification access; Android binds
 * it (and keeps the process alive) for as long as that lasts.
 */
class NotificationListener : NotificationListenerService() {
    private val core get() = (application as NectarlinkApplication).core
    private val reader by lazy { NotificationReader(this) }
    private val limiter = LiveRateLimiter { notification -> core.notificationPosted(notification) }
    private val worker = java.util.concurrent.Executors.newSingleThreadScheduledExecutor { r ->
        Thread(r, "nectarlink-notif-reader").apply { isDaemon = true }
    }

    /** Keys already sent, so an update that shouldn't alert again doesn't. */
    private val sent = java.util.Collections.synchronizedSet(mutableSetOf<String>())

    /** Updates whose turn hasn't come, unread, with the ranking they came with. Only the worker uses it. */
    private val waiting = HashMap<String, Pair<StatusBarNotification, RankingMap?>>()
    private val swiped = SwipedDownloads()
    @Volatile private var lastAppliedHint: Int? = null

    override fun onListenerConnected() {
        if (Preferences.isAppQuit(this)) {
            requestUnbind()
            return
        }
        instance = this
        lastAppliedHint = null
        if (isPcActive()) applyHostHints(true)
        work {
            val snapshot = runCatching { activeNotifications?.toList().orEmpty() }.getOrDefault(emptyList())
            val ranking = runCatching { currentRanking }.getOrNull()
            limiter.clear()
            waiting.clear()
            swiped.clear()
            sent.clear()
            val (calls, others) = snapshot.partition { core.appCalls.isAppCall(it) }
            calls.forEach { reportCall(it, ranking) }
            // Calls that ended while Android had disconnected this.
            core.appCalls.keepOnly(calls.mapTo(HashSet()) { it.key })
            val items = others.mapNotNull { sbn ->
                readSafely(sbn, ranking, update = false)?.also { sent.add(sbn.key) }
            }
            core.notificationAccessChanged(true, items)
        }
    }

    override fun onListenerDisconnected() {
        if (instance === this) instance = null
        lastAppliedHint = null
        val allowed = hasAccess(this)
        work {
            limiter.clear()
            waiting.clear()
            swiped.clear()
            sent.clear()
            // Taken away for good: how a call goes on can't be told any more.
            if (!allowed) core.appCalls.keepOnly(emptySet())
            core.notificationAccessChanged(false, emptyList())
        }
        // Still allowed: the system let go of it (a vendor killed the app, say).
        // Without asking to be bound again, PCs get no notifications until the
        // app is opened.
        // Not after Quit: then the app let go on purpose, and asking again would
        // bounce between bind and unbind inside Android without end.
        if (shouldRebind(
                quit = Preferences.isAppQuit(this),
                allowed = allowed,
            )
        ) {
            requestRebind(component(this))
        }
    }

    override fun onNotificationPosted(sbn: StatusBarNotification, rankingMap: RankingMap?) {
        val key = sbn.key
        // A call or an alarm, which Android would light an asleep screen for:
        // a screen turned off for PCs lights too, so it shows (#1424).
        sbn.notification?.let { n ->
            if (n.fullScreenIntent != null) core.lightScreenForAlert(key, n.`when`)
        }
        work {
            // A call in another app goes to PCs as a call, not a notification (#434).
            if (core.appCalls.isAppCall(sbn)) {
                reportCall(sbn, rankingMap)
                if (sent.remove(key)) core.notificationRemoved(key)
                return@work
            }
            // A call's notification that stopped being one ("Call ended") ends it.
            core.appCalls.removed(sbn)
            // An update that can't alert, sooner after the last than PCs get one (a
            // download's progress): only the newest is read, when its turn comes. Reading
            // them takes the app's name, icon and pictures each time.
            val wait = if (key in sent && isQuietUpdate(sbn.notification?.flags ?: 0)) limiter.waitFor(key) else 0L
            if (wait > 0L) {
                if (waiting.put(key, sbn to rankingMap) == null) {
                    scheduleAfter(wait) { waiting.remove(key)?.let { (latest, ranking) -> mirror(latest, ranking) } }
                }
                return@work
            }
            waiting.remove(key)
            mirror(sbn, rankingMap)
        }
    }

    /** Reads a notification and passes it on to PCs. On the worker. */
    private fun mirror(sbn: StatusBarNotification, rankingMap: RankingMap?) {
        val key = sbn.key
        if (swiped.holdsBack(key) { isDownload(sbn) }) return
        val notification = readSafely(sbn, rankingMap, update = key in sent, livePost = true)
        if (notification == null) {
            // Something we mirrored may have turned into something we don't
            // (e.g. it became ongoing); take it away on the PC.
            limiter.cancel(key)
            if (sent.remove(key)) core.notificationRemoved(key)
            return
        }
        sent.add(key)
        limiter.onPosted(notification)
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification, rankingMap: RankingMap?, reason: Int) {
        val key = sbn.key
        work {
            swiped.onRemoved(key, reason) { isDownload(sbn) }
            core.appCalls.removed(sbn)
            waiting.remove(key)
            limiter.cancel(key)
            if (sent.remove(key)) core.notificationRemoved(key)
        }
    }

    private fun isDownload(sbn: StatusBarNotification): Boolean =
        runCatching { SwipedDownloads.isDownload(reader.live(sbn)) }.getOrDefault(false)

    private fun reportCall(sbn: StatusBarNotification, rankingMap: RankingMap?) {
        // Do Not Disturb's own answer for this notification (#1058).
        val matches = rankingMap?.let { map ->
            val ranking = Ranking()
            ranking.takeIf { map.getRanking(sbn.key, it) }?.matchesInterruptionFilter()
        }
        val quiet = CallDnd.quietByRanking(currentInterruptionFilter, matches)
        val app = reader.appName(sbn.packageName)
        core.appCalls.posted(sbn, reader.callerName(sbn), { reader.callerPhoto(sbn) }, app, quiet)
    }

    override fun onDestroy() {
        if (instance === this) instance = null
        // Android's onDestroy calls onListenerDisconnected, which still needs
        // the worker; shut it down after (queued work still runs).
        super.onDestroy()
        worker.shutdown()
    }

    /**
     * Runs [task] on the worker. Android can still deliver a callback after
     * onDestroy (one queued just before it); that one is dropped, since the
     * disconnect already told the core notification access is gone.
     */
    private fun work(task: () -> Unit) {
        try {
            worker.execute { if (!Preferences.isAppQuit(this)) task() }
        } catch (_: java.util.concurrent.RejectedExecutionException) {
        }
    }

    internal fun applyHostHints(pcActive: Boolean) {
        val quiet = pcActive && app.nectarlink.android.ui.Preferences.isQuietWhileUsingPc(this)
        val hint = desiredHostHint(quiet)
        if (!shouldApplyHostHint(hint, lastAppliedHint)) return
        runCatching {
            requestListenerHints(hint)
            lastAppliedHint = hint
        }
    }

    private fun readSafely(
        sbn: StatusBarNotification,
        ranking: RankingMap?,
        update: Boolean,
        livePost: Boolean = false,
    ) = runCatching {
        reader.read(sbn, ranking, update = update, livePost = livePost)
    }.onFailure { err ->
        if (err is VirtualMachineError) throw err
        Crashes.caught(this, "NotificationListener.read", err)
    }.getOrNull()

    /** Re-reads active notifications after Elevated grants sensitive notification access. */
    internal fun refreshActive() {
        work {
            val items = runCatching {
                val ranking = currentRanking
                activeNotifications.orEmpty()
                    .filterNot { core.appCalls.isAppCall(it) }
                    .filterNot { sbn -> swiped.holdsBack(sbn.key) { isDownload(sbn) } }
                    .mapNotNull { sbn -> readSafely(sbn, ranking, update = true)?.also { sent.add(sbn.key) } }
            }.getOrDefault(emptyList())
            core.notificationsRefreshed(items)
        }
    }

    /** What a PC asks for, on the listener that's connected now. */
    internal fun dismiss(key: String) = cancelNotification(key)

    /** What's in the shade now, for what a PC asks about a conversation. */
    internal fun active(): List<StatusBarNotification> =
        runCatching { activeNotifications?.toList().orEmpty() }.getOrDefault(emptyList())

    /** Runs [task] on the worker after [delayMs], unless the listener has shut down or the app quit. */
    internal fun scheduleAfter(delayMs: Long, task: () -> Unit) {
        try {
            worker.schedule(
                { if (!Preferences.isAppQuit(this)) task() },
                delayMs,
                java.util.concurrent.TimeUnit.MILLISECONDS,
            )
        } catch (_: java.util.concurrent.RejectedExecutionException) {
        }
    }

    internal fun find(key: String): StatusBarNotification? =
        runCatching { getActiveNotifications(arrayOf(key)) }.getOrNull()?.firstOrNull()

    companion object {
        /**
         * Whether to ask Android to bind the listener again after it let go: only while
         * access is still allowed and the app wasn't quit. After Quit the listener unbinds
         * itself, and asking again would bounce between bind and unbind without end.
         */
        internal fun shouldRebind(quit: Boolean, allowed: Boolean): Boolean = allowed && !quit

        /** Whether an update with these flags makes no sound, whatever it says. */
        internal fun isQuietUpdate(flags: Int): Boolean = flags and android.app.Notification.FLAG_ONLY_ALERT_ONCE != 0

        /** The connected listener, if notification access is granted. */
        @Volatile
        internal var instance: NotificationListener? = null
            private set

        @Volatile
        private var pcActive: Boolean = false

        fun isPcActive(): Boolean = pcActive

        internal fun desiredHostHint(quiet: Boolean): Int =
            if (quiet) HINT_HOST_DISABLE_NOTIFICATION_EFFECTS else 0

        internal fun shouldApplyHostHint(desired: Int, lastApplied: Int?): Boolean =
            desired != lastApplied

        /**
         * Updates whether the user is actively using a paired PC (`pc_active`
         * toggle). When active and the user turned on "Quiet while you use the
         * PC", Android's `HINT_HOST_DISABLE_NOTIFICATION_EFFECTS` silences the
         * phone's own notification sound and vibration; notifications still
         * reach the PC either way. Cleared automatically when all PCs disconnect.
         */
        fun setPcActive(active: Boolean) {
            pcActive = active
            instance?.applyHostHints(active)
        }

        /** Applies the quiet setting again after it changed. */
        fun refreshHostHints() {
            instance?.applyHostHints(isPcActive())
        }

        /** Whether the user granted notification access to this app. */
        fun hasAccess(context: Context): Boolean =
            NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)

        /**
         * Whether this listener may read notifications Android 15+ marks
         * sensitive (such as one-time verification codes). Before Android 15
         * listeners aren't redacted by this app-op.
         */
        fun canReadSensitive(context: Context): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) return true
            val ops = context.getSystemService(AppOpsManager::class.java) ?: return false
            return runCatching {
                // Deprecated on 37 for attribution-aware checks; this one is only the app's own.
                @Suppress("DEPRECATION")
                ops.unsafeCheckOpNoThrow(OP_SENSITIVE, Process.myUid(), context.packageName) == AppOpsManager.MODE_ALLOWED
            }.getOrDefault(false)
        }

        private const val OP_SENSITIVE = "android:receive_sensitive_notifications"

        fun component(context: Context) = ComponentName(context, NotificationListener::class.java)

        /** Android's notification access screen, on NectarLink's own switch where possible. */
        fun settingsIntent(context: Context): Intent =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS).putExtra(
                    Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME,
                    component(context).flattenToString(),
                )
            } else {
                Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
            }.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
