// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import android.Manifest
import android.app.AppOpsManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import android.os.Process
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.edit
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mirror.AssistListing
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Pause for banking apps: many banking apps refuse to run while Developer
 * options, USB or Wireless debugging are on, or while an accessibility
 * service is enabled, all of which NectarLink's Elevated and Assist use.
 * While an app the user chose is in front, NectarLink turns those off, and
 * turns back on exactly what it turned off once the user leaves.
 *
 * Changing them needs WRITE_SECURE_SETTINGS (Elevated grants it once), and
 * knowing the app in front needs usage access. What was turned off is saved
 * before anything changes, so it comes back after a crash or a reboot too.
 */
object BankingPause {
    private const val TAG = "BankingPause"
    private const val PREFS = "banking_pause"
    private const val APPS = "apps"
    /** Saved while paused: what was on before, to turn back on. */
    private const val PAUSED = "paused"
    private const val WAS_DEVELOPER = "was_developer"
    private const val WAS_USB_DEBUGGING = "was_usb_debugging"
    private const val WAS_WIRELESS_DEBUGGING = "was_wireless_debugging"
    private const val WAS_ACCESSIBILITY = "was_accessibility"
    private const val OTHER_SERVICES = "other_services"
    private const val ORIGINAL_SERVICES = "original_services"
    private const val PAUSED_OTHER_SERVICES = "paused_other_services"

    private const val DEVELOPER = Settings.Global.DEVELOPMENT_SETTINGS_ENABLED
    private const val USB_DEBUGGING = Settings.Global.ADB_ENABLED
    private const val WIRELESS_DEBUGGING = "adb_wifi_enabled"

    /** Its name for [AssistListing.listedFor]'s retry. */
    private const val LISTING_KEY = "banking_pause"

    private const val CHANNEL = "banking_pause"
    private const val NOTIFICATION_ID = 41
    private const val ACTION_RESUME = "app.nectarlink.action.BANKING_RESUME"

    private val _paused = MutableStateFlow(false)
    /** Whether things are paused for a banking app now. */
    val paused: StateFlow<Boolean> = _paused.asStateFlow()

    /** What the last pause couldn't turn off (#931). */
    enum class Shortfall {
        /** Paused, but Android kept some of the settings on. */
        PARTLY,
        /** Settings were on and none could be turned off, so it didn't pause. */
        NOTHING,
    }

    private val _shortfall = MutableStateFlow<Shortfall?>(null)
    /** What the last pause couldn't turn off, until things are back on or a pause works. */
    val shortfall: StateFlow<Shortfall?> = _shortfall.asStateFlow()

    /** After a pause that changed nothing, the app in front doesn't try again before this ([SystemClock.elapsedRealtime]). */
    @Volatile private var retryAfterMs = 0L
    private const val RETRY_FAILED_MS = 60_000L

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Brings the in-memory state in line with what's saved (at process start). */
    fun init(context: Context) {
        _paused.value = prefs(context).getBoolean(PAUSED, false)
    }

    fun isPaused(context: Context): Boolean = BuildConfig.BANKING_PAUSE && prefs(context).getBoolean(PAUSED, false)

    /**
     * Waits until the chosen apps change. With none chosen there's nothing to
     * watch for, so the service waits here instead of checking every 15 s.
     */
    suspend fun awaitAppsChange(context: Context) {
        val changed = kotlinx.coroutines.channels.Channel<Unit>(kotlinx.coroutines.channels.Channel.CONFLATED)
        val listener = android.content.SharedPreferences.OnSharedPreferenceChangeListener { _, key ->
            if (key == null || key == APPS) changed.trySend(Unit)
        }
        val prefs = prefs(context)
        prefs.registerOnSharedPreferenceChangeListener(listener)
        try {
            // Apps chosen just before the listener was there: no need to wait.
            if (apps(context).isNotEmpty()) return
            changed.receive()
        } finally {
            prefs.unregisterOnSharedPreferenceChangeListener(listener)
        }
    }

    /**
     * Waits until usage access or settings permission might have changed (AppOps
     * usage-stats mode change, Elevated state change, banking-apps list change,
     * or screen return) instead of polling every 15 s while a permission is missing.
     */
    internal suspend fun awaitReadyChange(
        context: Context,
        screenWake: Channel<Unit>,
        elevatedChanges: Flow<Unit> = Elevated.changes,
        elevatedState: Flow<*> = Elevated.state,
        timeoutMs: Long? = null,
    ) {
        val ops = context.getSystemService(AppOpsManager::class.java)
        val sharedPrefs = prefs(context)
        var opListener: AppOpsManager.OnOpChangedListener? = null
        var prefListener: android.content.SharedPreferences.OnSharedPreferenceChangeListener? = null
        awaitWakeEvent(
            ready = { isReady(context) || apps(context).isEmpty() },
            register = { wake ->
                if (ops != null) {
                    val listener = AppOpsManager.OnOpChangedListener { _, _ -> wake() }
                    if (runCatching {
                            ops.startWatchingMode(AppOpsManager.OPSTR_GET_USAGE_STATS, context.packageName, listener)
                        }.onFailure { Log.w(TAG, "usage stats mode watcher failed", it) }.isSuccess
                    ) {
                        opListener = listener
                    }
                }
                val watcher = android.content.SharedPreferences.OnSharedPreferenceChangeListener { _, key ->
                    if (key == null || key == APPS) wake()
                }
                sharedPrefs.registerOnSharedPreferenceChangeListener(watcher)
                prefListener = watcher
            },
            unregister = {
                opListener?.let { listener ->
                    opListener = null
                    runCatching { ops?.stopWatchingMode(listener) }
                }
                prefListener?.let { listener ->
                    prefListener = null
                    runCatching { sharedPrefs.unregisterOnSharedPreferenceChangeListener(listener) }
                }
            },
            screenWake = screenWake,
            elevatedChanges = elevatedChanges,
            elevatedState = elevatedState,
            timeoutMs = timeoutMs,
        )
    }

    /** The banking apps the user chose, by package; none in a build without banking pause (`BuildConfig.BANKING_PAUSE`). */
    fun apps(context: Context): Set<String> =
        if (!BuildConfig.BANKING_PAUSE) emptySet() else prefs(context).getStringSet(APPS, emptySet()).orEmpty().toSet()

    fun setApps(context: Context, apps: Set<String>) {
        prefs(context).edit { putStringSet(APPS, apps.toSet()) }
        _shortfall.value = null
        retryAfterMs = 0L
        // Removing the app that's paused for leaves nothing to stay paused for.
        if (apps.isEmpty() && isPaused(context)) resume(context)
    }

    fun selectedOtherServices(context: Context): Set<String> =
        if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY) {
            prefs(context).getStringSet(OTHER_SERVICES, emptySet()).orEmpty().toSet()
        } else emptySet()

    @Synchronized
    fun setSelectedOtherServices(context: Context, selected: Set<String>) {
        if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY) {
            prefs(context).edit { putStringSet(OTHER_SERVICES, selected.toSet()) }
        }
    }

    /** Whether NectarLink may change these settings (granted when Elevated first starts). */
    fun canChangeSettings(context: Context): Boolean =
        context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED

    /** Whether NectarLink can see which app is in front (Settings › Usage access). */
    fun hasUsageAccess(context: Context): Boolean {
        if (!BuildConfig.BANKING_PAUSE) return false
        val ops = context.getSystemService(AppOpsManager::class.java) ?: return false
        val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ops.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        } else {
            @Suppress("DEPRECATION")
            ops.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        }
        return mode == AppOpsManager.MODE_ALLOWED
    }

    /** Ready to work: something chosen, and both permissions. */
    fun isReady(context: Context): Boolean =
        apps(context).isNotEmpty() && canChangeSettings(context) && hasUsageAccess(context)

    /**
     * Turns off Wireless and USB debugging, Developer options and NectarLink's
     * accessibility service, saving what was on first. Does nothing if
     * already paused or not allowed. Each setting is turned off and checked on
     * its own, so one Android refuses doesn't keep the rest on; when settings
     * were on and none of them could be turned off, it doesn't count as
     * paused (#931).
     *
     * [bank] is the banking app it pauses for, when known; [fromShortcut] when
     * the user opened it from its "Open with banking pause" shortcut.
     */
    @Synchronized
    fun pause(context: Context, bank: String? = null, fromShortcut: Boolean = false) {
        if (!BuildConfig.BANKING_PAUSE || isPaused(context) || !canChangeSettings(context)) return
        // A final poll may have started just before the service stopped.
        if (!fromShortcut && !ConnectionService.runningInForeground) return
        if (Preferences.isAppQuit(context) || !Preferences.isBackgroundServiceEnabled(context)) return
        // The last try changed nothing: don't stop and start everything again every poll.
        if (!fromShortcut && SystemClock.elapsedRealtime() < retryAfterMs) return
        // Restore the phone's on-screen keyboard before turning Assist off (#921).
        app.nectarlink.android.mirror.SoftKeyboardHider.onReset()
        val resolver = context.contentResolver
        val selected = selectedOtherServices(context)
        val original = if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && selected.isNotEmpty() && Elevated.running && ConnectionService.runningInForeground) {
            runCatching { enabledServices(context) }.getOrNull()
        } else null
        val othersToPause = if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && original != null) {
            runCatching { BankingServiceChoices.eligible(context) }.getOrDefault(emptyList())
                .map { it.component }
                .filter { it in selected && AccessibilityServices.containsExact(original, it) }
                .toSet()
        } else emptySet()
        val saved = prefs(context)
        // The additional pause needs Elevated before the legacy debugging writes can stop it.
        val additionalSettings: List<Triple<String, () -> Boolean, () -> Boolean>> =
            if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && othersToPause.isNotEmpty()) {
                listOf(Triple(
                    PAUSED_OTHER_SERVICES,
                    { enabledServices(context).let { current -> othersToPause.all { AccessibilityServices.containsExact(current, it) } } },
                    { pauseOtherServices(context, othersToPause) },
                ))
            } else emptyList()
        val settings = additionalSettings + listOf<Triple<String, () -> Boolean, () -> Boolean>>(
            Triple(WAS_WIRELESS_DEBUGGING, { global(context, WIRELESS_DEBUGGING) }, { Settings.Global.putInt(resolver, WIRELESS_DEBUGGING, 0) }),
            Triple(WAS_USB_DEBUGGING, { global(context, USB_DEBUGGING) }, { Settings.Global.putInt(resolver, USB_DEBUGGING, 0) }),
            Triple(WAS_DEVELOPER, { global(context, DEVELOPER) }, { Settings.Global.putInt(resolver, DEVELOPER, 0) }),
            Triple(WAS_ACCESSIBILITY, { isAccessibilityEnabled(context) }, { setAccessibility(context, false) }),
        )
        val wasOn = settings.associate { (key, isOn, _) -> key to runCatching { isOn() }.getOrDefault(false) }
        // Saved before anything changes, so a crash halfway still restores.
        val persisted = saved.edit().apply {
            putBoolean(PAUSED, true)
            wasOn.forEach { (key, on) -> if (!BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY || key != PAUSED_OTHER_SERVICES) putBoolean(key, on) }
            if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && wasOn[PAUSED_OTHER_SERVICES] == true) {
                putString(ORIGINAL_SERVICES, original)
                putStringSet(PAUSED_OTHER_SERVICES, othersToPause)
            }
        }.commit()
        if (!persisted) {
            saved.edit {
                remove(PAUSED)
                settings.forEach { remove(it.first) }
                if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY) remove(ORIGINAL_SERVICES)
            }
            stopMirroring()
            _shortfall.value = Shortfall.NOTHING
            Log.w(TAG, "couldn't save banking pause recovery")
            return
        }
        val outcome = PauseOutcome.of(
            settings.map { (key, isOn, turnOff) ->
                key to if (wasOn.getValue(key)) {
                    PauseAttempt(
                        wasOn = true,
                        written = runCatching { turnOff() }.onFailure { Log.w(TAG, "couldn't turn off $key", it) }.getOrDefault(false),
                        onAfter = runCatching { isOn() }.getOrNull(),
                    )
                } else {
                    PauseAttempt(wasOn = false, written = false, onAfter = false)
                }
            },
        )
        outcome.stayedOn.forEach { Log.w(TAG, "$it stayed on") }
        _shortfall.value = outcome.shortfall
        if (outcome.stopsMirroring) stopMirroring()
        if (outcome.stopsElevated) Elevated.pauseForBanking()
        if (!outcome.paused) {
            // Nothing changed for the banking app: not paused, and nothing to turn back on.
            saved.edit(commit = true) {
                settings.filterNot { BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && it.first == PAUSED_OTHER_SERVICES }.forEach { remove(it.first) }
                if (!BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY || !saved.contains(ORIGINAL_SERVICES)) remove(PAUSED)
            }
            if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && saved.contains(ORIGINAL_SERVICES)) resume(context)
            retryAfterMs = SystemClock.elapsedRealtime() + RETRY_FAILED_MS
            Log.w(TAG, "couldn't pause for a banking app")
            return
        }
        // Only what's off now comes back on later.
        if (outcome.stayedOn.isNotEmpty()) saved.edit(commit = true) {
            outcome.stayedOn.filterNot { BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && it == PAUSED_OTHER_SERVICES }.forEach { remove(it) }
        }
        _paused.value = true
        Log.i(TAG, "paused for a banking app")
        showNotification(context, bank.takeUnless { fromShortcut })
    }

    /** Turns back on exactly what [pause] turned off. */
    @Synchronized
    fun resume(context: Context) = restore(context, restartRuntime = true)

    private fun restore(context: Context, restartRuntime: Boolean) {
        if (!BuildConfig.BANKING_PAUSE) return
        val saved = prefs(context)
        if (!saved.getBoolean(PAUSED, false)) return
        val resolver = context.contentResolver
        val original = if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY) saved.getString(ORIGINAL_SERVICES, null) else null
        val othersRestored = !BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY || original == null || runCatching {
            restoreServices(context, original, saved.getStringSet(PAUSED_OTHER_SERVICES, emptySet()).orEmpty())
        }.getOrDefault(false)
        // Each one on its own, and remembered until it's back on: forgetting a
        // setting that couldn't be restored would leave it off for good.
        val restores: Map<String, () -> Boolean> = linkedMapOf(
            WAS_DEVELOPER to { Settings.Global.putInt(resolver, DEVELOPER, 1) },
            WAS_USB_DEBUGGING to { Settings.Global.putInt(resolver, USB_DEBUGGING, 1) },
            WAS_WIRELESS_DEBUGGING to { Settings.Global.putInt(resolver, WIRELESS_DEBUGGING, 1) },
            WAS_ACCESSIBILITY to { setAccessibility(context, true, original) },
        )
        val notBack = PauseOutcome.notRestored(
            restores.keys.toList(),
            wasOn = { saved.getBoolean(it, false) },
            restore = { key ->
                runCatching { restores.getValue(key)() }.getOrDefault(false)
                    .also { back -> if (!back) Log.w(TAG, "couldn't turn $key back on") }
            },
        )
        saved.edit(commit = true) {
            restores.keys.filterNot { it in notBack }.forEach { remove(it) }
        }
        if (notBack.isNotEmpty() || !othersRestored) return
        if (!saved.edit().remove(PAUSED).apply {
                if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY) remove(ORIGINAL_SERVICES).remove(PAUSED_OTHER_SERVICES)
            }.commit()) return
        _paused.value = false
        _shortfall.value = null
        Log.i(TAG, "turned back on after a banking app")
        context.getSystemService(NotificationManager::class.java)?.cancel(NOTIFICATION_ID)
        if (restartRuntime) {
            // Elevated waited while paused; with debugging back it starts again.
            Elevated.onNetworkChanged()
            // Assist came back as Pause found it; off again if only a PC needs it.
            AssistOnDemand.reconcile(context)
        }
    }

    /** At process start: a pause left over from before (a crash, a reboot) with nothing to wait for ends now. */
    @Synchronized
    fun restoreIfStranded(context: Context) {
        if (!isPaused(context)) return
        if (Preferences.isAppQuit(context) || !Preferences.isBackgroundServiceEnabled(context) ||
            Preferences.isUsbOnlyEnabled(context) || !isReady(context) ||
            (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && prefs(context).contains(ORIGINAL_SERVICES))
        ) {
            // Application startup initializes Elevated and Assist after persistent recovery.
            restore(context, restartRuntime = false)
        }
    }

    @Synchronized
    internal fun restoreOnStop(context: Context) = restore(context, restartRuntime = false)

    @Synchronized
    internal fun restoreOtherServicesOnServiceStop(context: Context) {
        if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && prefs(context).contains(ORIGINAL_SERVICES)) resume(context)
    }

    private fun stopMirroring() {
        app.nectarlink.android.mirror.MirrorService.stopCurrent(app.nectarlink.core.MirrorEndReason.BANKING_PAUSE)
        app.nectarlink.android.mirror.AppWindows.closeAllCurrent()
        app.nectarlink.android.mirror.PhoneScreenService.stopCurrent()
    }

    private fun global(context: Context, name: String): Boolean =
        runCatching { Settings.Global.getInt(context.contentResolver, name, 0) == 1 }.getOrDefault(false)

    private fun accessibilityComponent(context: Context): String =
        ComponentName(context, InputService::class.java).flattenToString()

    private fun enabledServices(context: Context): String? =
        Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)

    private fun pauseOtherServices(context: Context, selected: Set<String>): Boolean {
        // A constant false in store builds, so R8 drops BankingServiceChoices there.
        if (!BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY) return false
        if (!Elevated.running || !ConnectionService.runningInForeground) return false
        val stillEligible = BankingServiceChoices.eligible(context).map { it.component }.toSet()
        val current = enabledServices(context)
        if (!selected.all { it in stillEligible && AccessibilityServices.containsExact(current, it) }) return false
        return writeServiceList(context, AccessibilityServices.withoutExact(current, selected))
    }

    private fun restoreServices(context: Context, original: String, paused: Set<String>): Boolean {
        val restored = AccessibilityServices.restorePaused(enabledServices(context), original, paused)
        return writeServiceList(context, restored)
    }

    private fun writeServiceList(context: Context, services: List<String>): Boolean {
        if (!BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY) return false
        val resolver = context.contentResolver
        val value = AccessibilityServices.join(services)
        if (AccessibilityServices.parse(enabledServices(context)) != services &&
            !Settings.Secure.putString(resolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES, value)
        ) return false
        // Never turn accessibility off over a service added during the write.
        if (services.isEmpty() && AccessibilityServices.parse(enabledServices(context)).isNotEmpty()) return false
        Settings.Secure.putInt(resolver, Settings.Secure.ACCESSIBILITY_ENABLED, AccessibilityServices.enabledFlag(services))
        return AccessibilityServices.parse(enabledServices(context)) == services
    }

    private fun isAccessibilityEnabled(context: Context): Boolean {
        val enabled = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
        return AccessibilityServices.contains(enabled, accessibilityComponent(context))
    }

    /**
     * Whether Android took the change. Off, the service is hidden from the
     * banking app too (#931). On, Android takes it only once it lists the
     * service again: until then this writes nothing and says no, so [resume]
     * keeps it saved and stays paused, and [resume] runs again once Android
     * lists it (unless a banking app is in front again by then,
     * [bankingAppInFront]).
     */
    private fun setAccessibility(context: Context, on: Boolean, original: String? = null): Boolean {
        if (!on) return writeAccessibility(context, false).also { AssistListing.reconcile(context) }
        val app = context.applicationContext
        val ours = accessibilityComponent(context)
        return AssistListing.listedFor(context, LISTING_KEY, retry = { resume(app) }) {
            if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && original != null && AccessibilityServices.containsExact(original, ours)) {
                restoreServices(context, original, setOf(ours))
            } else writeAccessibility(context, true)
        }
            ?: false.also { Log.i(TAG, "accessibility back on once Android lists it") }
    }

    /** A chosen banking app is in front while paused: Assist waiting to come back stays off. */
    fun bankingAppInFront(context: Context) {
        AssistListing.cancel(context, LISTING_KEY)
    }

    private fun writeAccessibility(context: Context, on: Boolean): Boolean {
        val resolver = context.contentResolver
        val ours = accessibilityComponent(context)
        val others = AccessibilityServices.without(
            Settings.Secure.getString(resolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES),
            ours,
        )
        val services = if (on) others + ours else others
        val listed = Settings.Secure.putString(resolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES, AccessibilityServices.join(services))
        val enabled = Settings.Secure.putInt(resolver, Settings.Secure.ACCESSIBILITY_ENABLED, AccessibilityServices.enabledFlag(services))
        return listed && enabled
    }

    // ---- The app in front ----

    /** Follows the app in front from usage events. */
    class Foreground(context: Context) {
        private val usage = context.getSystemService(UsageStatsManager::class.java)
        private val power = context.getSystemService(PowerManager::class.java)
        private val keyguard = context.getSystemService(android.app.KeyguardManager::class.java)
        /** The first read looks back an hour, to know what's in front already. */
        private var lastQueryMs = System.currentTimeMillis() - 3_600_000
        private var wasLocked = false
        /** The app last brought to the front, as far as the events say. */
        var current: String? = null
            private set

        /** Reads the events since the last call; returns the app in front (or [PauseDecider.LOCKED_PACKAGE] when locked or off). */
        fun poll(): String? {
            val now = System.currentTimeMillis()
            if (power?.isInteractive == false || keyguard?.isKeyguardLocked == true) {
                wasLocked = true
                current = null
                lastQueryMs = now
                return PauseDecider.LOCKED_PACKAGE
            }
            val fromMs = if (wasLocked) {
                wasLocked = false
                (now - 5_000).coerceAtMost(lastQueryMs)
            } else {
                lastQueryMs
            }
            val events = runCatching { usage?.queryEvents(fromMs, now) }.getOrNull()
            lastQueryMs = now
            if (events != null) {
                val event = UsageEvents.Event()
                while (events.hasNextEvent()) {
                    events.getNextEvent(event)
                    // ACTIVITY_RESUMED (Android 10+) has the same value.
                    @Suppress("DEPRECATION")
                    if (event.eventType == UsageEvents.Event.MOVE_TO_FOREGROUND) {
                        val pkg = event.packageName
                        if (current != null || pkg !in PauseDecider.NEUTRAL_PACKAGES) {
                            current = pkg
                        }
                    }
                }
            }
            return current ?: PauseDecider.LOCKED_PACKAGE
        }
    }

    // ---- The notification while paused ----

    /**
     * The notification while paused. For a pause the app in front started
     * ([bank]), and no shortcut for that app yet, it also says to use one: many
     * banking apps check before NectarLink can see them open.
     */
    private fun showNotification(context: Context, bank: String?) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.banking_channel), NotificationManager.IMPORTANCE_LOW)
                .apply { setShowBadge(false) },
        )
        val resume = PendingIntent.getBroadcast(
            context, 0, Intent(context, ResumeReceiver::class.java).setAction(ACTION_RESUME),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val text = context.getString(R.string.banking_paused_text)
        val hint = bank?.takeIf { OpenWithPauseActivity.canPin(context) && !OpenWithPauseActivity.isPinned(context, it) }
            ?.let { pkg ->
                val label = runCatching {
                    context.packageManager.getApplicationLabel(context.packageManager.getApplicationInfo(pkg, 0)).toString()
                }.getOrNull() ?: return@let null
                context.getString(R.string.banking_paused_shortcut, label)
            }
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.banking_paused_title))
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(if (hint == null) text else "$text\n\n$hint"))
            .setOngoing(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .addAction(0, context.getString(R.string.banking_turn_back_on), resume)
            .build()
        runCatching { manager.notify(NOTIFICATION_ID, notification) }
    }

    /** The notification's Turn back on. */
    class ResumeReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == ACTION_RESUME && !app.nectarlink.android.mirror.PcInput.answeredByPc(context)) resume(context.applicationContext)
        }
    }
}
