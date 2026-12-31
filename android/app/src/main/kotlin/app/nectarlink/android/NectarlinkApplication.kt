// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android

import android.app.Application
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.service.notification.NotificationListenerService
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import app.nectarlink.android.banking.BankingPause
import app.nectarlink.android.core.Core
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.tasks.TaskReminderRules
import app.nectarlink.android.tasks.TaskReminders
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.update.AppUpdater
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Starts the core with the process and keeps it for the app's lifetime. */
class NectarlinkApplication : Application(), DefaultLifecycleObserver {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @Volatile private var initializedCore: Core? = null

    val core: Core by lazy { Core(this, scope).also { initializedCore = it } }

    /** Returns [core] if already initialized without triggering lazy startup on callers. */
    fun coreIfInitialized(): Core? = initializedCore

    /** Updates from GitHub releases (release builds only). */
    val updater: AppUpdater by lazy { AppUpdater(this) }

    private var pendingStopJob: Job? = null

    /** Since this process started, the user opened NectarLink or tapped one of its tiles or widgets. */
    @Volatile private var openedHere = false

    private val prefListener =
        SharedPreferences.OnSharedPreferenceChangeListener { _, key ->
            if (key == Preferences.BACKGROUND_SERVICE_ENABLED) {
                Elevated.syncWatchdog()
                if (Preferences.isBackgroundServiceEnabled(this)) {
                    pendingStopJob?.cancel()
                    pendingStopJob = null
                } else {
                    if (!isInForeground()) {
                        scheduleStop()
                    }
                }
            } else if (key == Preferences.USB_ONLY) {
                Elevated.syncWatchdog()
            }
        }

    override fun onCreate() {
        super<Application>.onCreate()
        // First, so a crash anywhere after is kept.
        app.nectarlink.android.diag.Crashes.install(this)
        // Before anything reads a setting: Android restored them from another phone, or before a reset.
        Preferences.forgetOldPhone(this)
        // Before anything reads whether NectarLink is quit: Android's Stop button counts as that.
        val lastExit = app.nectarlink.android.service.AndroidStop.noteAtStart(this)
        lastConfig = Configuration(resources.configuration)
        // The widgets already on the home screen keep their look (#1442).
        scope.launch(Dispatchers.IO) { app.nectarlink.android.widget.WidgetConfigs.rememberPlaced(this@NectarlinkApplication) }
        // Before the core starts: its network code reads the phone's DNS servers.
        app.nectarlink.android.core.AndroidContext.install(this)
        // Before anything reads a setting: an import of another phone's, if the app stopped during it.
        runCatching { app.nectarlink.android.settings.SettingsImport.resume(this) }
            .onFailure { app.nectarlink.android.diag.Crashes.caught(this, "SettingsImport.resume", it) }
        // Before Elevated: it waits while paused for a banking app.
        if (BuildConfig.BANKING_PAUSE) {
            BankingPause.init(this)
            BankingPause.restoreIfStranded(this)
        }
        // The media volume, if the app stopped while the phone's sound played on the PC.
        app.nectarlink.android.mirror.PhoneQuiet.end(this)
        // The rotation, if it stopped while a PC had the phone turned.
        app.nectarlink.android.mirror.PhoneRotation.giveBack(this)
        // The call volume, if it stopped while a call's sound was on a PC (#133).
        app.nectarlink.android.calls.CallEarpiece.end(this)
        Elevated.init(this)
        // Hide the phone's on-screen keyboard while a PC types on it (#921).
        app.nectarlink.android.mirror.SoftKeyboardHider.init(this)
        // Assist only while a PC uses the phone, if the user chose that (#400).
        app.nectarlink.android.banking.AssistOnDemand.init(this)
        // Assist's service hidden from other apps while it's off (#931); after
        // the two above, which may turn it back on.
        app.nectarlink.android.mirror.AssistListing.init(this)
        // What the phone offers PCs follows Elevated starting and stopping.
        Elevated.onChange = {
            core.refreshNotificationAccess()
            core.onElevatedChanged()
            app.nectarlink.android.mirror.PhoneRotation.giveBack(this)
            app.nectarlink.android.banking.AssistOnDemand.reconcile(this)
        }
        Elevated.onClipboardChanged = { text, html, timestampMs -> core.onElevatedClipboardChanged(text, html, timestampMs) }
        Elevated.onSensitiveCopied = { text, timestampMs -> core.onElevatedSensitiveCopied(text, timestampMs) }
        Elevated.onClipboardImageChanged = { event -> core.onElevatedClipboardImageChanged(event) }
        Elevated.onInputBlocked = { core.onElevatedInputBlocked() }
        // The phone's screen, dark for PCs, lit again on the phone (#1424).
        Elevated.onScreenLitHere = { core.screenLitHere(app.nectarlink.core.ScreenLit.PICKED_UP) }

        // A build the phone sees in a feed is passed on to its PCs.
        updater.onFeedSeen = { channel, version -> core.announceUpdate(channel, version) }

        // After Quit, opening NectarLink in any way starts it again.
        registerActivityLifecycleCallbacks(ResumeOnOpen(::resumeAfterQuit))
        // What a PC's taps may reach (its own screens are for the phone's owner).
        registerActivityLifecycleCallbacks(app.nectarlink.android.mirror.PcInput.Screens)
        ProcessLifecycleOwner.get().lifecycle.addObserver(this)
        getSharedPreferences("appearance", Context.MODE_PRIVATE)
            .registerOnSharedPreferenceChangeListener(prefListener)

        // Desk clock reminders (#1470): the alarm is gone after a force stop or when Android's
        // exact alarm permission is taken away. A moment later, so an alarm that started the
        // app is handled as itself.
        scope.launch {
            delay(REMINDERS_DELAY_MS)
            TaskReminders.check(this@NectarlinkApplication, TaskReminderRules.Trigger.Check)
        }

        // Android may note its Stop button only once this process is there already.
        scope.launch {
            if (app.nectarlink.android.service.AndroidStop.notedLater(this@NectarlinkApplication, lastExit) { openedHere }) {
                quit()
            }
        }

        // USB-only starts through UsbWakeReceiver or a visible activity, not a widget redraw.
        fun startInBackground() {
            if (Preferences.canReconnectInBackground(this)) core.start()
        }
        if (Preferences.canReconnectInBackground(this)) {
            android.view.Choreographer.getInstance().postFrameCallback {
                scope.launch { startInBackground() }
            }
            scope.launch {
                delay(120)
                startInBackground()
            }
        }
    }

    private var lastConfig: Configuration? = null

    /** Widgets show the phone's language and text size, and before Android 12 its night mode is drawn into them. */
    override fun onConfigurationChanged(newConfig: Configuration) {
        super<Application>.onConfigurationChanged(newConfig)
        val changed = lastConfig?.diff(newConfig) ?: 0
        lastConfig = Configuration(newConfig)
        if (changed and WIDGET_CONFIG == 0) return
        scope.launch(Dispatchers.IO) { app.nectarlink.android.widget.Widgets.redraw(this@NectarlinkApplication) }
    }

    override fun onStart(owner: LifecycleOwner) {
        pendingStopJob?.cancel()
        pendingStopJob = null
        core.start()
        app.nectarlink.android.wifi.WifiOffers.askAgain(this)
    }

    override fun onStop(owner: LifecycleOwner) {
        // Android may end the app without warning from here on.
        runCatching { app.nectarlink.core.flushHealth() }
        if (!Preferences.isBackgroundServiceEnabled(this) || Preferences.isUsbOnlyEnabled(this)) {
            scheduleStop()
        }
    }

    fun onBackgroundServiceDisabled() {
        if (!isInForeground()) {
            scheduleStop()
        }
    }

    fun quitApp(): Job {
        Preferences.setAppQuit(this, true)
        return quit()
    }

    /** Ends everything that runs, once NectarLink is noted as quit. */
    private fun quit(): Job {
        app.nectarlink.android.service.ComeBack.cancel(this)
        Elevated.disarmWatchdog()
        app.nectarlink.android.mirror.SoftKeyboardHider.onReset()
        pendingStopJob?.cancel()
        pendingStopJob = null
        NotificationListener.setPcActive(false)
        NotificationListener.instance?.requestUnbind()
        ConnectionService.stop(this)
        listOf(
            app.nectarlink.android.mirror.MirrorService::class.java,
            app.nectarlink.android.mirror.PhoneScreenService::class.java,
            app.nectarlink.android.recorder.RecorderService::class.java,
            app.nectarlink.android.mic.MicService::class.java,
            app.nectarlink.android.webcam.WebcamService::class.java,
            app.nectarlink.android.calls.CallAudioService::class.java,
        ).forEach { stopService(Intent(this, it)) }
        val stopped = core.stop(closed = true)
        return scope.launch {
            stopped.join()
            // The helper gets a moment to end. Behind a start that hangs it ends later, and Quit is done.
            withTimeoutOrNull(HELPER_STOP_MS) { Elevated.stopSoon().join() }
            app.nectarlink.android.mirror.PhoneScreenShare.clearOthers(getSystemService(NotificationManager::class.java))
        }
    }

    fun resumeAfterQuit() {
        openedHere = true
        if (!Preferences.isAppQuit(this)) return
        Preferences.setAppQuit(this, false)
        if (NotificationListener.hasAccess(this)) {
            NotificationListenerService.requestRebind(ComponentName(this, NotificationListener::class.java))
        }
        core.start()
    }

    /**
     * The user tapped a tile or widget: after Android's Stop button that starts NectarLink again.
     * After Quit in the app it doesn't. Whether it did. Android allows a foreground service here.
     */
    fun resumeAfterAndroidStop(): Boolean {
        openedHere = true
        if (!Preferences.isStoppedByAndroid(this)) return false
        resumeAfterQuit()
        ConnectionService.start(this, fromForeground = false, allowForegroundFallback = true)
        return true
    }

    private fun isInForeground(): Boolean =
        ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    private fun isStopEligible(): Boolean =
        !isInForeground() && (!Preferences.isBackgroundServiceEnabled(this) || isUsbOnlyIdle())

    /** USB only with no PC on the cable: nothing to keep running; the PC starts it again. */
    private fun isUsbOnlyIdle(): Boolean =
        Preferences.isUsbOnlyEnabled(this) && core.state.value.devices.none { it.online }

    /** The connection service ended because USB only has no PC to serve. */
    fun onUsbIdle() {
        if (!isInForeground()) scheduleStop()
    }

    private fun scheduleStop() {
        pendingStopJob?.cancel()
        pendingStopJob = scope.launch(Dispatchers.IO) {
            delay(STOP_DELAY_MS)
            if (!isStopEligible()) return@launch

            while (core.busy.value) {
                core.busy.first { !it }
                delay(STOP_IDLE_DEBOUNCE_MS)
                if (!isStopEligible()) return@launch
            }

            if (isStopEligible()) {
                core.stop()
            }
        }
    }

    companion object {
        const val STOP_DELAY_MS = 5_000L
        private const val REMINDERS_DELAY_MS = 5_000L

        /** How long Quit waits for the Elevated helper to stop. */
        private const val HELPER_STOP_MS = 1_000L

        /** Android's CONFIG_ASSETS_PATHS, which its SDK keeps to itself: new Material You colours come with it. */
        private const val CONFIG_ASSETS_PATHS = Int.MIN_VALUE

        /** What of the phone's configuration the widgets are drawn from, not how it's turned. */
        private const val WIDGET_CONFIG = ActivityInfo.CONFIG_UI_MODE or ActivityInfo.CONFIG_LOCALE or
            ActivityInfo.CONFIG_LAYOUT_DIRECTION or ActivityInfo.CONFIG_FONT_SCALE or ActivityInfo.CONFIG_DENSITY or
            CONFIG_ASSETS_PATHS
        const val STOP_IDLE_DEBOUNCE_MS = 2_000L
    }
}
