// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.app.ActivityManager
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.net.wifi.WifiManager
import android.os.Build
import android.os.LocaleList
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleService
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.lifecycle.lifecycleScope
import app.nectarlink.android.bluetooth.networkHelps
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.audio.PcSoundInBackground
import app.nectarlink.android.banking.BankingPause
import app.nectarlink.android.banking.PauseDecider
import app.nectarlink.android.banking.awaitScreenWake
import app.nectarlink.android.banking.bankingPollWaitMs
import app.nectarlink.android.banking.bankingReadyTimeoutMs
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.elevated.AppWatchdog
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.notifications.ChannelNames
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.RingActivity
import app.nectarlink.android.usb.AdbState
import app.nectarlink.core.countHealth
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * Keeps this phone reachable by its paired PCs while the app is in the
 * background: a foreground service (type "connected device") with an
 * ongoing notification, plus, while the screen is on, the Wi-Fi multicast
 * lock that local discovery needs on Android.
 */
class ConnectionService : LifecycleService() {
    private var multicastLock: WifiManager.MulticastLock? = null
    private var screenReceiver: BroadcastReceiver? = null
    /** False when [registerScreenWake] did not stick. The poll must not idle or wait for the screen with no wake. */
    @Volatile private var screenWakeRegistered = false
    /** One pending screen return is enough. A burst must not queue a spin. */
    private val screenWake = Channel<Unit>(Channel.CONFLATED)
    private var foregroundStarted = false
    /** What the ongoing notification shows now. */
    private var postedLook: OngoingLook? = null
    /** The languages it's written in. */
    private var locales: LocaleList? = null

    override fun onCreate() {
        super.onCreate()
        startedOnScreen = false
        locales = resources.configuration.locales
        createConnectionChannel(this)
        // Foreground first, even when this is about to stop. Android wants startForeground()
        // after every startForegroundService() (a PC's USB wake after Quit is one), and stopping
        // before it crashes the app (#980).
        if (!startInForeground(initialStatus())) {
            // Refused now, perhaps not later.
            ComeBack.sync(this)
            stopAndRestore()
            return
        }
        foregroundStarted = true
        startedOnScreen = isInFront()
        if (Preferences.isAppQuit(this)) {
            stopAndRestore()
            return
        }
        runningInForeground = true
        createSecondaryChannels(this)
        multicastLock = getSystemService(WifiManager::class.java)
            ?.createMulticastLock("nectarlink-discovery")
            ?.apply { setReferenceCounted(false) }
        setDiscoveryLock(getSystemService(PowerManager::class.java)?.isInteractive != false)
        registerScreenWake()

        lifecycleScope.launch {
            val core = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) {
                (application as NectarlinkApplication).core
            }
            setDiscoveryLock(getSystemService(PowerManager::class.java)?.isInteractive != false)
            // Posted again only when what it shows changes, and a PC that drops
            // for a moment and comes back changes nothing: each post can bring
            // the status bar down over a full-screen app on some phones (#1101).
            launch {
                core.state
                    .map {
                        val status = Status.of(it)
                        val unpaired = it.status is app.nectarlink.android.core.CoreStatus.Ready && status.paired == 0
                        unpaired to OngoingLook.of(status)
                    }
                    .distinctUntilChanged()
                    .collectLatest { (unpaired, look) ->
                        if (unpaired) {
                            ComeBack.cancel(this@ConnectionService)
                            stopAndRestore()
                            return@collectLatest
                        }
                        if (OngoingLook.waitsBeforeShowing(postedLook, look)) delay(DROP_GRACE_MS)
                        fun post(next: OngoingLook) {
                            if (next == postedLook) return
                            postedLook = next
                            postedWhileBlocked = !NotificationManagerCompat.from(this@ConnectionService).areNotificationsEnabled()
                            getSystemService(NotificationManager::class.java)
                                ?.notify(ONGOING_ID, ongoingNotification(next))
                        }
                        if (look.line == OngoingLook.Line.USB_ONLY) {
                            AdbState.waitChanges(this@ConnectionService).collect { post(look.copy(usbWait = it)) }
                        } else {
                            post(look)
                        }
                    }
            }
            // The alarm that brings this back has its place only while the battery isn't limited.
            launch {
                core.state.map { it.backgroundUnrestricted to it.usbOnly }.distinctUntilChanged().collect { ComeBack.sync(this@ConnectionService) }
            }
            // USB only: with no PC on the cable there's nothing to keep running or to show. The
            // PC starts this again when it connects (usb.rs). The wait covers the PC's first
            // connection after it woke the app, and a cable that's briefly out.
            launch {
                core.state
                    .map { it.usbOnly && it.status is app.nectarlink.android.core.CoreStatus.Ready && it.devices.none { d -> d.online } }
                    .distinctUntilChanged()
                    .collectLatest { idle ->
                        if (!idle) return@collectLatest
                        delay(USB_IDLE_GRACE_MS)
                        stopAndRestore()
                        (application as NectarlinkApplication).onUsbIdle()
                    }
            }
            // USB only doesn't need Wi-Fi to stay awake for multicast.
            launch {
                core.state.map { it.usbOnly }.distinctUntilChanged().collect {
                    setDiscoveryLock(getSystemService(PowerManager::class.java)?.isInteractive != false)
                }
            }
            launch {
                var shown: ShownRing? = null
                combine(
                    core.state.map { it.ringingPeer to it.ringingFrom }.distinctUntilChanged(),
                    core.ringSource,
                ) { ringing, source -> ringing to source }.collectLatest { (ringing, source) ->
                    val (peer, from) = ringing
                    val manager = getSystemService(NotificationManager::class.java)
                    if (peer == null) {
                        shown = null
                        manager?.cancel(RINGING_ID)
                        return@collectLatest
                    }
                    // Who makes the sound is known a moment later; a new source replaces this wait.
                    if (source == null) delay(RING_SOURCE_MS)
                    val before = shown
                    val next = ShownRing(peer, from.orEmpty(), source?.channel)
                    if (next == before) return@collectLatest
                    shown = next
                    // At the time limit only the sound ends.
                    val quieted = before?.channel != null && next.channel == null
                    manager?.notify(RINGING_ID, ringingNotification(next.from, next.channel, alertOnce = quieted))
                    if (before?.copy(channel = next.channel) != next &&
                        getSystemService(KeyguardManager::class.java)?.isKeyguardLocked != true
                    ) {
                        showRingScreen()
                    }
                }
            }
        }
        // Updates while the app is in the background (they install by themselves when
        // allowed). AppUpdater checks hourly on Nightly and daily on Stable, so waking hourly is cheap.
        lifecycleScope.launch {
            val updater = (application as NectarlinkApplication).updater
            while (true) {
                runCatching { updater.updateIfDue() }.onFailure { Log.i(TAG, "update check failed", it) }
                delay(UPDATE_WAKE_MS)
            }
        }
        // Pause for banking apps: follow the app in front while it's set up.
        // Screen returns end the idle wait and start a fresh resume countdown.
        // With the screen off and nothing paused, it only waits for the screen.
        if (BuildConfig.BANKING_PAUSE) lifecycleScope.launch(kotlinx.coroutines.Dispatchers.Default) {
            val context = applicationContext
            val power = getSystemService(PowerManager::class.java)
            var decider = PauseDecider()
            var foreground: BankingPause.Foreground? = null
            var readyUntilMs = 0L
            while (true) {
                if (BankingPause.apps(context).isEmpty()) {
                    // Nothing chosen: wait for a choice rather than look every 15 s.
                    foreground = null
                    decider = PauseDecider()
                    BankingPause.awaitAppsChange(context)
                    continue
                }
                // The permissions change rarely, so not on every look at the app in front.
                val nowMs = SystemClock.elapsedRealtime()
                val lookAgain = nowMs >= readyUntilMs
                if (lookAgain) readyUntilMs = nowMs + BANKING_READY_EVERY_MS
                if (lookAgain && !BankingPause.isReady(context)) {
                    readyUntilMs = 0L
                    if (BankingPause.isPaused(context)) BankingPause.resume(context)
                    // Chosen, but a permission is missing: wait for Usage Access,
                    // Elevated, a choice change, or a screen return instead of polling,
                    // with a long screen-on fallback for PC `adb shell pm grant`.
                    foreground = null
                    decider = PauseDecider()
                    val timeoutMs = bankingReadyTimeoutMs(
                        power?.isInteractive != false,
                        screenWakeRegistered,
                        BANKING_READY_FALLBACK_MS,
                    )
                    BankingPause.awaitReadyChange(context, screenWake, timeoutMs = timeoutMs)
                    continue
                }
                val follow = foreground ?: BankingPause.Foreground(context).also { foreground = it }
                val pkg = follow.poll()
                if (screenWake.tryReceive().isSuccess || pkg == null) decider = PauseDecider()
                when (decider.decide(pkg, BankingPause.apps(context), BankingPause.isPaused(context), System.currentTimeMillis())) {
                    PauseDecider.Action.PAUSE -> BankingPause.pause(context, bank = pkg)
                    PauseDecider.Action.RESUME -> BankingPause.resume(context)
                    null -> if (pkg != null && BankingPause.isPaused(context) && pkg in BankingPause.apps(context)) {
                        BankingPause.bankingAppInFront(context)
                    }
                }
                val wait = bankingPollWaitMs(
                    screenInteractive = power?.isInteractive != false,
                    wakeAvailable = screenWakeRegistered,
                    paused = BankingPause.isPaused(context),
                    pollMs = BANKING_POLL_MS,
                    idleMs = BANKING_IDLE_MS,
                )
                if (awaitScreenWake(wait, screenWake)) decider = PauseDecider()
            }
        }
    }

    private fun stopAndRestore(startId: Int? = null) {
        endBankingWatch(this)
        if (startId == null) stopSelf() else stopSelf(startId)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)
        val requiresForeground = intentRequiresForeground(
            intent?.action,
            intent?.getBooleanExtra(EXTRA_FOREGROUND_START, false) == true,
        )
        if (shouldPromoteBeforeStop(requiresForeground, foregroundStarted)) {
            createConnectionChannel(this)
            foregroundStarted = startInForeground(initialStatus())
            if (foregroundStarted) runningInForeground = true
        }
        if (Preferences.isAppQuit(this)) {
            stopAndRestore(startId)
            return START_NOT_STICKY
        }
        if (!foregroundStarted) {
            stopAndRestore(startId)
            return START_NOT_STICKY
        }
        if (intent?.action == ACTION_USB_WAKE) {
            // The PC started this through adb. Settings that want no service here say so.
            if (!Preferences.isUsbOnlyEnabled(this) && !Preferences.isBackgroundServiceEnabled(this)) {
                stopAndRestore(startId)
                return START_NOT_STICKY
            }
            (application as NectarlinkApplication).core.start()
        }
        if (intent?.action == ACTION_WATCHDOG_WAKE) {
            // Started by the Elevated helper after the phone closed NectarLink (#1165).
            if (!Preferences.canReconnectInBackground(this)) {
                Elevated.disarmWatchdog()
                stopAndRestore(startId)
                return START_NOT_STICKY
            }
            Log.i(TAG, "restarted by Elevated watchdog")
            runCatching { countHealth("watchdog", "ok") }
            (application as NectarlinkApplication).core.start()
        }
        if (intent?.action == ACTION_ON_SCREEN) {
            startInForeground(initialStatus())
            if (startedOnScreen) PcSoundInBackground.clear(this)
        }
        if (intent?.action == ACTION_REPOST) {
            postedLook?.let {
                postedWhileBlocked = false
                getSystemService(NotificationManager::class.java)?.notify(ONGOING_ID, ongoingNotification(it))
            }
        }
        return START_STICKY
    }

    /** Another language: Android keeps a shown notification and the channels' names in the old one. */
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (newConfig.locales == locales) return
        locales = newConfig.locales
        ChannelNames.refresh(this)
        val manager = getSystemService(NotificationManager::class.java) ?: return
        postedLook?.let { manager.notify(ONGOING_ID, ongoingNotification(it)) }
    }

    override fun onDestroy() {
        runningInForeground = false
        if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY) BankingPause.restoreOtherServicesOnServiceStop(this)
        foregroundStarted = false
        unregisterScreenWake()
        multicastLock?.runCatching { if (isHeld) release() }
        val interactive = getSystemService(PowerManager::class.java)?.isInteractive != false
        (application as? NectarlinkApplication)?.coreIfInitialized()?.onScreenInteractiveChanged(interactive)
        getSystemService(NotificationManager::class.java)?.let {
            it.cancel(ONGOING_ID)
            it.cancel(RINGING_ID)
        }
        super.onDestroy()
    }

    /**
     * Holds the multicast lock only while the screen is on. With it held,
     * Wi-Fi wakes the phone for every multicast packet on the network (mDNS,
     * SSDP from TVs and speakers), all night. With the screen off, the phone
     * and its PCs reach each other at the addresses they last had; a pairing
     * screen holds a lock of its own.
     */
    private fun setDiscoveryLock(on: Boolean) {
        val core = (application as? NectarlinkApplication)?.coreIfInitialized()
        val hold = on && core?.state?.value?.usbOnly != true
        multicastLock?.runCatching { if (hold) { if (!isHeld) acquire() } else if (isHeld) release() }
        core?.onScreenInteractiveChanged(on)
    }

    /**
     * Screen on and user present are system broadcasts. Registered only while
     * this service is alive, so a restart cannot leave a receiver behind, and
     * the receiver does not start the service.
     */
    private fun registerScreenWake() {
        if (screenReceiver != null) return
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                val action = intent.action
                if (action == Intent.ACTION_SCREEN_OFF) {
                    screenWake.tryReceive()
                    return setDiscoveryLock(false)
                }
                val core = (application as NectarlinkApplication).core
                if (action == android.os.PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED) {
                    // Out of Doze: the network is back, so are the connections?
                    val power = getSystemService(android.os.PowerManager::class.java)
                    if (power?.isDeviceIdleMode == false) core.reconnectIfOffline()
                    return
                }
                if (action != Intent.ACTION_SCREEN_ON && action != Intent.ACTION_USER_PRESENT) return
                setDiscoveryLock(true)
                screenWake.trySend(Unit)
                core.reconnectIfOffline()
                if (action == Intent.ACTION_USER_PRESENT && core.state.value.ringingPeer != null) showRingScreen()
            }
        }
        val filter = IntentFilter().apply {
            addAction(android.os.PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED)
            addAction(Intent.ACTION_SCREEN_ON)
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_USER_PRESENT)
        }
        val registered = runCatching {
            ContextCompat.registerReceiver(this, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
        }.onFailure {
            Log.w(TAG, "screen wake receiver failed", it)
        }.isSuccess
        if (!registered) return
        screenReceiver = receiver
        screenWakeRegistered = true
    }

    private fun unregisterScreenWake() {
        // Drop the flag first so a poll still in the loop cannot idle with the receiver already gone.
        screenWakeRegistered = false
        val receiver = screenReceiver ?: return
        screenReceiver = null
        runCatching { unregisterReceiver(receiver) }
    }

    private fun initialStatus(): Status =
        (application as? NectarlinkApplication)?.coreIfInitialized()?.state?.value?.let(Status::of)
            ?: Status.starting(Preferences.isUsbOnlyEnabled(this))

    private fun startInForeground(status: Status): Boolean = runCatching {
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
        } else {
            0
        }
        val look = OngoingLook.of(status).let {
            if (it.line == OngoingLook.Line.USB_ONLY) it.copy(usbWait = AdbState.waitingFor(this)) else it
        }
        ServiceCompat.startForeground(this, ONGOING_ID, ongoingNotification(look), type)
        postedLook = look
        postedWhileBlocked = !NotificationManagerCompat.from(this).areNotificationsEnabled()
    }.onFailure {
        android.util.Log.w("ConnectionService", "can't enter foreground", it)
        // Kept in the report's feature counts too: the log is often left out,
        // and this is what turns into Android's foreground-service crash (#1184).
        runCatching { countHealth("foreground", foregroundFailureCode(it)) }
    }.isSuccess

    /** The connection, as the ongoing notification reads it ([OngoingLook]). */
    internal data class Status(
        val connected: List<String>,
        val paired: Int,
        val noNetwork: Boolean,
        val pause: app.nectarlink.android.core.DialingPause?,
        val usbOnly: Boolean,
    ) {
        companion object {
            fun of(state: CoreState) = Status(
                state.devices.filter { it.online }.map { it.name },
                // Nobody knows yet while the core starts, so it doesn't say that nothing is paired.
                if (state.status is app.nectarlink.android.core.CoreStatus.Starting) maxOf(state.devices.size, 1) else state.devices.size,
                // Not trying to reach PCs then (#397), so it shouldn't look like it is.
                // With only PCs that are reached over Bluetooth, no network is missing.
                noNetwork = !state.hasNetwork && !state.awayMode && !state.usbOnly && state.networkHelps,
                pause = state.dialingPause.takeIf { !state.awayMode && state.networkHelps },
                usbOnly = state.usbOnly,
            )

            fun starting(usbOnly: Boolean) = Status(
                connected = emptyList(),
                paired = 1,
                noNetwork = false,
                pause = null,
                usbOnly = usbOnly,
            )
        }
    }

    /**
     * What the ongoing notification shows: its line, and the PC's name or how
     * many are connected. Nothing else about the connection goes in it, so it
     * changes only when its words or buttons do.
     */
    internal data class OngoingLook(
        val line: Line,
        val pc: String = "",
        val count: Int = 0,
        val usbWait: AdbState.Wait = AdbState.Wait.CABLE,
    ) {
        enum class Line { CONNECTED, CONNECTED_MANY, NOT_PAIRED, USB_ONLY, NO_NETWORK, STOPPED_LOOKING, UNKNOWN_NETWORK, WAITING }

        val connected: Boolean get() = line == Line.CONNECTED || line == Line.CONNECTED_MANY

        companion object {
            fun of(status: Status): OngoingLook = when {
                status.connected.size == 1 -> OngoingLook(Line.CONNECTED, pc = status.connected[0])
                status.connected.size > 1 -> OngoingLook(Line.CONNECTED_MANY, count = status.connected.size)
                status.paired == 0 -> OngoingLook(Line.NOT_PAIRED)
                status.usbOnly -> OngoingLook(Line.USB_ONLY)
                status.noNetwork -> OngoingLook(Line.NO_NETWORK)
                status.pause == app.nectarlink.android.core.DialingPause.GaveUp -> OngoingLook(Line.STOPPED_LOOKING)
                status.pause == app.nectarlink.android.core.DialingPause.UnknownNetwork -> OngoingLook(Line.UNKNOWN_NETWORK)
                else -> OngoingLook(Line.WAITING)
            }

            /**
             * Whether [next] waits [DROP_GRACE_MS] before it shows: the last PC
             * just went, and it often comes straight back (a Wi-Fi hand-over,
             * a path that changed). Coming back in that time shows nothing.
             */
            fun waitsBeforeShowing(shown: OngoingLook?, next: OngoingLook): Boolean =
                shown != null && shown.connected && !next.connected && next.line != Line.NOT_PAIRED
        }
    }

    private fun ongoingNotification(look: OngoingLook): Notification {
        val text = when (look.line) {
            OngoingLook.Line.CONNECTED -> getString(R.string.notification_connected_to, look.pc)
            OngoingLook.Line.CONNECTED_MANY -> resources.getQuantityString(
                R.plurals.notification_connected_pcs,
                look.count,
                look.count,
            )
            OngoingLook.Line.NOT_PAIRED -> getString(R.string.notification_not_paired)
            OngoingLook.Line.USB_ONLY -> getString(look.usbWait.message)
            OngoingLook.Line.NO_NETWORK -> getString(R.string.notification_waiting_network)
            OngoingLook.Line.STOPPED_LOOKING -> getString(R.string.notification_stopped_looking)
            OngoingLook.Line.UNKNOWN_NETWORK -> getString(R.string.notification_unknown_network)
            OngoingLook.Line.WAITING -> getString(R.string.notification_waiting)
        }
        val builder = NotificationCompat.Builder(this, CHANNEL_CONNECTION)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(text)
            .setContentIntent(openApp())
            .setOngoing(true)
            .setSilent(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
        if (look.usbWait == AdbState.Wait.PC) {
            builder.setStyle(NotificationCompat.BigTextStyle().setBigContentTitle(getString(R.string.settings_usb_only_title)).bigText(text))
        }
        if (look.connected) {
            val sendClip = PendingIntent.getActivity(
                this, 2, SendActivity.sendClipboardIntent(this), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val sendFiles = PendingIntent.getActivity(
                this, 3, SendActivity.sendFilesIntent(this), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            builder.addAction(0, getString(R.string.action_send_clipboard), sendClip)
            builder.addAction(0, getString(R.string.action_send_files), sendFiles)
        } else {
            // Waiting for a PC is when turning this off makes sense. While one is
            // connected, Settings still has it.
            val stopService = PendingIntent.getBroadcast(
                this, 4, Intent(this, ButtonReceiver::class.java).setAction(ACTION_STOP_SERVICE),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            builder.addAction(0, getString(R.string.action_stop_service), stopService)
        }
        return builder.build()
    }

    private fun showRingScreen() {
        // Android can restrict this background launch. The alarm notification also opens the screen.
        runCatching { startActivity(RingActivity.intent(this)) }
    }

    /** The ringing notification as it was last posted. */
    private data class ShownRing(val peer: String, val from: String, val channel: String?)

    /** With a [channel] that rings ([app.nectarlink.android.core.SystemRing]), Android repeats its sound until the notification goes. */
    private fun ringingNotification(from: String, channel: String?, alertOnce: Boolean): Notification {
        val open = PendingIntent.getActivity(
            this, RINGING_ID, RingActivity.intent(this), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getBroadcast(
            this, 1, Intent(this, ButtonReceiver::class.java).setAction(ACTION_STOP_RINGING),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val title = if (from.isEmpty()) getString(R.string.ringing_title_unknown) else getString(R.string.ringing_title, from)
        return NotificationCompat.Builder(this, channel ?: CHANNEL_RINGING)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentIntent(open)
            // Play allows full-screen intents only to calling and alarm apps: there it rings
            // with a heads-up notification.
            .apply { if (!BuildConfig.PLAY) setFullScreenIntent(open, true) }
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setOngoing(true)
            .addAction(0, getString(R.string.action_stop_ringing), stop)
            .setDeleteIntent(stop)
            .setOnlyAlertOnce(alertOnce)
            .build()
            .apply { if (channel != null) flags = flags or Notification.FLAG_INSISTENT }
    }

    private fun openApp(): PendingIntent = PendingIntent.getActivity(
        this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
    )

    /**
     * The buttons of this service's notifications. Not the service itself: that one other
     * apps can start with DUMP, so it only takes what wakes it.
     */
    class ButtonReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val app = context.applicationContext as NectarlinkApplication
            when (intent.action) {
                ACTION_STOP_SERVICE -> {
                    Preferences.setBackgroundServiceEnabled(context, false)
                    stop(context)
                    app.onBackgroundServiceDisabled()
                }
                ACTION_STOP_RINGING -> app.core.stopRinging()
            }
        }
    }

    internal enum class StartStrategy {
        SKIP,
        START_SERVICE,
        START_FOREGROUND_SERVICE,
    }

    companion object {
        private const val TAG = "Nectarlink"
        private const val UPDATE_WAKE_MS = 1L * 3600 * 1000
        /** How often to look at the app in front while the screen is on and Pause for banking apps is set up. */
        private const val BANKING_POLL_MS = 800L
        /** Screen off while a banking pause is on, so the pause still ends after the screen goes off. */
        private const val BANKING_IDLE_MS = 15_000L
        /** How often the permissions behind Pause for banking apps are looked at again while it works. */
        private const val BANKING_READY_EVERY_MS = 10_000L
        /** Screen-on fallback while waiting for a missing banking-pause permission (e.g. `adb shell pm grant`). */
        private const val BANKING_READY_FALLBACK_MS = 180_000L
        private const val ONGOING_ID = 1
        private const val RINGING_ID = 2
        private const val CHANNEL_CONNECTION = "connection"
        private const val CHANNEL_RINGING = "ringing"
        private const val ACTION_STOP_RINGING = "app.nectarlink.action.STOP_RINGING"
        /** Sent by a PC's adb, see usb.rs. Both components ask for DUMP, which a user can grant any app, so it only wakes. */
        internal const val ACTION_USB_WAKE = "app.nectarlink.action.USB_WAKE"
        /** Sent by the Elevated shell helper when the phone closes NectarLink in the background (#1165). */
        internal const val ACTION_WATCHDOG_WAKE = AppWatchdog.ACTION_WAKE
        /** How long the ringing notification waits to hear who makes the sound. */
        private const val RING_SOURCE_MS = 300L
        private const val USB_IDLE_GRACE_MS = 5_000L
        /** How long a PC that dropped has to come back before the notification says it's gone. */
        internal const val DROP_GRACE_MS = 8_000L
        private const val ACTION_STOP_SERVICE = "app.nectarlink.action.STOP_SERVICE"
        private const val EXTRA_FOREGROUND_START = ForegroundServiceStart.EXTRA_FOREGROUND_START
        @Volatile
        internal var runningInForeground: Boolean = false
        /** Whether the running service was started, or started again, with the app on the screen. */
        @Volatile
        internal var startedOnScreen: Boolean = false
            private set
        private const val ACTION_ON_SCREEN = "app.nectarlink.action.ON_SCREEN"
        private const val ACTION_REPOST = "app.nectarlink.action.REPOST_ONGOING"
        /**
         * The ongoing notification last went out while notifications were off, so
         * Android dropped it: on a first setup the phone pairs before it asks for them.
         */
        @Volatile
        private var postedWhileBlocked: Boolean = false

        /** Back in the app with notifications now allowed: show the ongoing notification Android dropped. */
        fun repostIfAllowedNow(context: Context) {
            if (!runningInForeground || !postedWhileBlocked) return
            if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return
            runCatching { context.startService(Intent(context, ConnectionService::class.java).setAction(ACTION_REPOST)) }
        }

        internal fun intentRequiresForeground(action: String?, foregroundExtra: Boolean): Boolean =
            foregroundExtra || action == ACTION_USB_WAKE || action == ACTION_WATCHDOG_WAKE

        internal fun shouldPromoteBeforeStop(requiresForeground: Boolean, foregroundStarted: Boolean): Boolean =
            requiresForeground && !foregroundStarted

        /**
         * Starts the service from the background through [plain] (`startService`), which
         * arms no timer, and through [foreground] (`startForegroundService`) only when
         * Android refuses a background start ([IllegalStateException]) and
         * [allowForegroundFallback] is true. An app that's exempt from battery
         * optimization, or was just in use, may start a plain service from the
         * background; [onCreate] then enters the foreground, or stops cleanly if
         * it can't. A `startForegroundService` must reach `startForeground` within 5 to 10
         * seconds, or Android ends the app: a busy or throttled phone with battery
         * optimization or battery saver on missed it (#1111, #1350, #1364). Which call
         * started it, or why neither did.
         */
        internal fun startFromBackground(
            plain: () -> Unit,
            foreground: () -> Unit,
            allowForegroundFallback: Boolean = true,
        ): Result<StartStrategy> = ForegroundServiceStart.start(
            plain = plain,
            foreground = foreground,
            allowForegroundFallback = allowForegroundFallback,
        )

        internal fun resolveStartStrategy(
            backgroundServiceEnabled: Boolean,
            usbOnlyEnabled: Boolean,
            usbConnected: Boolean,
            fromForeground: Boolean,
            alreadyRunning: Boolean = false,
            allowForegroundFallback: Boolean = true,
        ): StartStrategy {
            if (alreadyRunning) return StartStrategy.SKIP
            if (!backgroundServiceEnabled) return StartStrategy.SKIP
            if (usbOnlyEnabled && !usbConnected) return StartStrategy.SKIP
            return if (fromForeground || !allowForegroundFallback) {
                StartStrategy.START_SERVICE
            } else {
                StartStrategy.START_FOREGROUND_SERVICE
            }
        }

        /**
         * Whether the running service is started once more, now that the app is on the screen:
         * Android 17 only lets it be heard in the background if it was started from there. The
         * service and its connections go on; its notification is posted once more.
         */
        internal fun startsAgain(sdk: Int, onScreen: Boolean, startedOnScreen: Boolean): Boolean =
            sdk >= Build.VERSION_CODES.CINNAMON_BUN && onScreen && !startedOnScreen

        /**
         * Whether Android has the app in front now. The app's own [ProcessLifecycleOwner] still
         * says so for a moment after it was left, and longer while the main thread is busy.
         */
        private fun isInFront(): Boolean = runCatching {
            val process = ActivityManager.RunningAppProcessInfo()
            ActivityManager.getMyMemoryState(process)
            process.importance <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
        }.getOrDefault(false)

        internal fun isProcessInForeground(): Boolean = runCatching {
            ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
        }.getOrDefault(false)

        /**
         * Starts the service.
         *
         * From the foreground ([fromForeground] true, or when the process lifecycle is
         * already [Lifecycle.State.STARTED]), uses [Context.startService] so Android does
         * not arm the `ForegroundServiceDidNotStartInTimeException` timeout; [onCreate]
         * still promotes to foreground when allowed and exits cleanly via [stopSelf] if
         * blocked by OEM or battery-saver rules.
         *
         * From the background, tries [Context.startService] first too. Only callers with
         * an explicit Android foreground-service start exemption (a Quick Settings tile
         * tap, a Companion Device presence wake, or boot/update) pass
         * [allowForegroundFallback] = true to fall back to
         * [ContextCompat.startForegroundService] when Android refuses the plain start.
         * Passive background callers leave it false so a phone with battery optimization
         * or battery saver on (#1111, #1364) never arms a foreground-service timer it
         * may not meet.
         *
         * Returns whether the service runs or was asked to start: false when the settings
         * want no service here (Quit, background service off, USB only with no cable) or
         * Android refused it.
         */
        @JvmOverloads
        fun start(
            context: Context,
            fromForeground: Boolean = isProcessInForeground(),
            allowForegroundFallback: Boolean = false,
        ): Boolean {
            if (Preferences.isAppQuit(context)) return false
            if (runningInForeground) {
                if (startsAgain(Build.VERSION.SDK_INT, fromForeground, startedOnScreen)) {
                    runCatching {
                        context.startService(Intent(context, ConnectionService::class.java).setAction(ACTION_ON_SCREEN))
                        // Left again before this ran: Android didn't count it, so the next time tries again.
                        if (isInFront()) startedOnScreen = true
                    }.onFailure { Log.w("ConnectionService", "can't start again from the screen", it) }
                }
                return true
            }
            val strategy = resolveStartStrategy(
                backgroundServiceEnabled = Preferences.isBackgroundServiceEnabled(context),
                usbOnlyEnabled = Preferences.isUsbOnlyEnabled(context),
                usbConnected = usbConnected(context),
                fromForeground = fromForeground,
                allowForegroundFallback = allowForegroundFallback,
            )
            val intent = Intent(context, ConnectionService::class.java)
            return when (strategy) {
                StartStrategy.SKIP -> false
                StartStrategy.START_SERVICE -> runCatching {
                    context.startService(intent)
                }.onFailure {
                    Log.w("ConnectionService", if (fromForeground) "can't start in foreground" else "can't start in background", it)
                }.getOrNull() != null
                StartStrategy.START_FOREGROUND_SERVICE -> startFromBackground(
                    plain = { context.startService(intent) },
                    foreground = {
                        intent.putExtra(EXTRA_FOREGROUND_START, true)
                        ContextCompat.startForegroundService(context, intent)
                    },
                    allowForegroundFallback = true,
                ).onFailure {
                    Log.w("ConnectionService", "can't start in background", it)
                }.isSuccess
            }
        }

        private fun usbConnected(context: Context): Boolean =
            (context.applicationContext as? NectarlinkApplication)?.coreIfInitialized()?.state?.value
                ?.devices?.any { it.online } == true

        private fun endBankingWatch(context: Context) {
            runningInForeground = false
            if (BuildConfig.BANKING_PAUSE) BankingPause.restoreOnStop(context)
        }

        fun stop(context: Context) {
            endBankingWatch(context)
            runCatching {
                context.stopService(Intent(context, ConnectionService::class.java))
            }
        }

        private fun createConnectionChannel(context: Context) {
            val manager = context.getSystemService(NotificationManager::class.java) ?: return
            manager.createNotificationChannel(
                NotificationChannel(
                    CHANNEL_CONNECTION, context.getString(R.string.channel_connection), NotificationManager.IMPORTANCE_LOW,
                ).apply { setShowBadge(false) },
            )
        }

        private fun createSecondaryChannels(context: Context) {
            val manager = context.getSystemService(NotificationManager::class.java) ?: return
            manager.createNotificationChannel(
                NotificationChannel(
                    CHANNEL_RINGING, context.getString(R.string.channel_ringing), NotificationManager.IMPORTANCE_HIGH,
                ).apply { setSound(null, null) },
            )
            app.nectarlink.android.files.TransferNotifications.createChannels(context)
            app.nectarlink.android.media.PcMedia.createChannel(context)
            app.nectarlink.android.links.LinkNotifications.createChannel(context)
            app.nectarlink.android.notifications.TaskNotifications.createChannels(context)
            app.nectarlink.android.webcam.WebcamService.createChannel(context)
            app.nectarlink.android.webcam.WebcamRequests.createChannel(context)
        }
    }
}

/**
 * Why entering the foreground failed, as a feature health code: `denied` when
 * Android refused it (a background start it doesn't allow, or a missing
 * permission), else `other`.
 */
internal fun foregroundFailureCode(error: Throwable): String = when {
    error is SecurityException -> "denied"
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
        error is android.app.ForegroundServiceStartNotAllowedException -> "denied"
    else -> "other"
}
