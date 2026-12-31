// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import android.view.KeyEvent
import androidx.core.content.edit
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.banking.AssistOnDemand
import app.nectarlink.android.banking.BankingPause
import app.nectarlink.android.calls.CallCompanion
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.PhoneDisplay
import app.nectarlink.android.core.ReconnectPolicy
import app.nectarlink.android.mirror.WheelOverSlider
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.usb.AdbState
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import app.nectarlink.services.ServiceStatus
import app.nectarlink.services.client.NectarlinkServiceClient
import app.nectarlink.services.client.NectarlinkServiceContract
import io.github.muntashirakon.adb.AbsAdbConnectionManager
import io.github.muntashirakon.adb.AdbPairingRequiredException
import io.github.muntashirakon.adb.AdbStream
import io.github.muntashirakon.adb.android.AdbMdns
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.io.OutputStreamWriter
import java.io.Writer
import java.net.InetAddress
import java.security.SecureRandom

/**
 * The Elevated level (docs/PLAN.md §4.6) through the phone's own wireless
 * debugging, with nothing else to install: the user pairs NectarLink once
 * with a pairing code, and from then on NectarLink connects to the phone's
 * debugging service and runs [InputServer] with the shell's permissions,
 * for real touch and keys on the mirrored screen.
 *
 * Wireless debugging turns itself off on a reboot or a new Wi-Fi network;
 * after the first pairing NectarLink may turn it back on itself
 * (WRITE_SECURE_SETTINGS, which it grants itself through the shell).
 */
object Elevated {
    sealed interface State {
        /** Never set up. */
        data object NotSetUp : State
        /** Set up, but wireless debugging is off (or the phone isn't on Wi-Fi). */
        data object Waiting : State
        data object Starting : State
        data object Running : State
        /** Pairing or starting failed. */
        data class Failed(val reason: Reason) : State
    }

    /**
     * Why starting failed. [RootDenied]: root didn't run NectarLink's command, or not as the
     * shell user. [RootNoGroups]: it did, but gave the shell user none of its groups, so the
     * helper couldn't open its socket (Magisk older than 26, #1250).
     */
    enum class Reason { WrongCode, NoPairingDialog, NotPaired, RootDenied, RootNoGroups, ShizukuNotRunning, ShizukuDenied, ShizukuRoot, Other }

    private const val TAG = "Elevated"

    /** How long the helper may take to set up a call's sound. */
    private const val CALL_AUDIO_ANSWER_MS = 3_000
    /** How long the helper has to prove it's the one we started ([HelperProof]). */
    private const val PROOF_MS = 3_000
    /** How long the helper may take over a PC's request for an app: a little more than it gives the command. */
    private const val MANAGE_APP_TIMEOUT_MS = 17_000
    /** Android's uids per user: a uid over this is a secondary user's. */
    private const val PER_USER_RANGE = 100_000
    private const val PREFS = "elevated"
    private const val PAIRED = "paired"
    /** Set up through root (the user chose Use root) rather than Wireless debugging. */
    private const val ROOT = "root"
    /** Set up through Shizuku (the user chose Use Shizuku), see [ShizukuElevated]. */
    private const val SHIZUKU = "shizuku"
    /** The helper kept running across app restarts, for a later process to reconnect to ([ShizukuShellRules.KeptHelper], #1246, #1165). */
    private const val KEPT_HELPER = "shizuku_helper"
    /** Which Elevated method started [KEPT_HELPER]: Shizuku, root, or Wireless debugging. */
    private const val KEPT_HELPER_METHOD = "kept_helper_method"
    private const val METHOD_SHIZUKU = "shizuku"
    private const val METHOD_ROOT = "root"
    private const val METHOD_WIRELESS = "wireless"
    /** Whether the Elevated helper brings NectarLink back if the phone closes it (#1165). */
    private const val WATCHDOG = "watchdog"
    private const val ANY_PAIRED = "any_paired"
    /** The version [compileIfUpdated] last asked Android to compile. */
    private const val COMPILED_VERSION = "compiled_version"
    /** Whether NectarLink turns Wireless debugging back on by itself (on unless turned off). */
    private const val TURN_ON_WIRELESS = "turn_on_wireless_debugging"
    /** Networks where Elevated started over Wireless debugging, oldest first ([WirelessDebuggingGuard]). */
    private const val WIRELESS_NETWORKS = "wireless_debugging_networks"
    /** Networks where the user said no to Wireless debugging, with when ([WirelessDebuggingGuard]). */
    private const val WIRELESS_DECLINED = "wireless_debugging_declined"
    /** Stopped on purpose ([held]), kept so a restart of the app doesn't undo it. */
    private const val HELD = "held"
    /** What Elevated gave that the user may also give in Android's settings ([GiveBack.Shared] keys). */
    private const val GAVE = "gave"
    /** How long the helper may take over one command that turning Elevated off gives back. */
    private const val GIVE_BACK_MS = 5_000L
    /** And for USB debugging off, which may end the helper before it answers. */
    private const val USB_DEBUGGING_OFF_MS = 2_000L
    /** How long after the helper starts the compile waits, so Android has recorded which code starting up uses. */
    private const val COMPILE_AFTER_MS = 2 * 60_000L

    private val _state = MutableStateFlow<State>(State.NotSetUp)
    val state: StateFlow<State> = _state.asStateFlow()

    private lateinit var context: Context
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()
    private var adb: Connection? = null
    private var shell: AdbStream? = null
    private var rootProcess: Process? = null
    @Volatile private var input: Writer? = null
    @Volatile private var socket: java.net.Socket? = null
    /** Where the helper listens, and the token it wants, while it runs. */
    @Volatile private var helper: Pair<Int, String>? = null
    private val _helperGeneration = java.util.concurrent.atomic.AtomicLong(0)
    @Volatile private var screenOffRequested = false

    /**
     * Whether the helper watches the clipboard: only while some device takes
     * this phone's copies by itself (#655). It's on until the app says.
     */
    @Volatile private var clipboardWatchWanted = true
    @Volatile private var serviceClient: NectarlinkServiceClient? = null
    @Volatile private var serviceStatus: ServiceStatus? = null

    /** True when the running helper was started through root (`su`), not Wireless debugging. */
    @Volatile var rootActive: Boolean = false
        private set

    /** True when the running helper was started through Shizuku. */
    @Volatile var shizukuActive: Boolean = false
        private set

    /**
     * True when the custom ROM's privileged Nectarlink Services package is available on this
     * device. Never in the Play build, which doesn't look for that separate app
     * (`BuildConfig.SERVICES_ADDON`; its manifest doesn't ask to see it either).
     */
    fun hasSystemService(context: Context): Boolean =
        BuildConfig.SERVICES_ADDON && NectarlinkServiceClient.isAvailable(context, requireSystemApp = true)

    fun hasSystemService(): Boolean =
        ::context.isInitialized && hasSystemService(context)

    /** True when connected to the custom ROM's Nectarlink Services binder after a verified handshake. */
    val romServiceActive: Boolean
        get() = serviceClient?.isConnected == true

    /** Capabilities reported by the connected custom ROM service, or 0L if unavailable/rejected. */
    val romServiceCapabilities: Long
        get() = if (romServiceActive) serviceStatus?.capabilities ?: 0L else 0L

    /** True when the shell-UID helper ([InputServer]) is actively running. */
    val helperRunning: Boolean
        get() = input != null

    /** True when the connected system service provides all core Elevated capabilities for this API level. */
    fun romServiceHasAllCapabilities(): Boolean =
        romServiceActive &&
            NectarlinkServiceContract.hasAllRequiredCapabilities(romServiceCapabilities, Build.VERSION.SDK_INT)

    val running: Boolean get() = input != null || romServiceActive

    /** Whether [flag] (one of [NectarlinkServiceContract].CAP_*) is active right now. */
    fun hasCapability(flag: Long): Boolean {
        if (input != null) {
            return when (flag) {
                NectarlinkServiceContract.CAP_CALL_AUDIO -> callAudioSupported
                NectarlinkServiceContract.CAP_CLIPBOARD_SYNC -> mainUser
                else -> true
            }
        }
        val client = serviceClient
        if (client != null && client.isConnected) {
            return serviceStatus?.hasCapability(flag) == true
        }
        return false
    }

    /**
     * The PC's mouse can come in at the top or bottom edge too (#1450). The
     * helper is this app's own and does; the system service is an app of its
     * own that only knows the sides ([NectarlinkServiceContract.ALLOWED_POINTER_EDGES]).
     */
    val takesPointerAtAnyEdge: Boolean
        get() = input != null && activeService(NectarlinkServiceContract.CAP_POINTER_FLOW) == null

    private fun activeService(requiredCapability: Long? = null): NectarlinkServiceClient? {
        val client = serviceClient?.takeIf { it.isConnected } ?: return null
        if (requiredCapability != null && serviceStatus?.hasCapability(requiredCapability) != true) return null
        return client
    }

    /**
     * Whether the phone is rooted (Magisk, KernelSU, APatch), so Elevated may
     * offer root as a way to start. Only looks: nothing asks for root until the
     * user picks it. KernelSU and APatch show `su` only to apps they already
     * allow, so their manager apps count too (#291). Not cached: allowing
     * NectarLink there and coming back shows it at once.
     */
    fun isRootAvailable(): Boolean =
        RootShell.SU_PATHS.any(::fileExists) ||
            (::context.isInitialized && RootManagers.anyInstalled(context.packageManager))

    private fun fileExists(path: String) = runCatching { java.io.File(path).exists() }.getOrDefault(false)

    /** Whether the user set Elevated up through root. */
    private fun usesRoot() = prefs().getBoolean(ROOT, false) && isRootAvailable()

    /** Whether the user set Elevated up through Shizuku. */
    fun usesShizuku(): Boolean = prefs().getBoolean(SHIZUKU, false)

    /** Whether the user set up normal Elevated (Wireless debugging, root, or Shizuku). */
    fun isSetUp() = paired() || usesRoot() || usesShizuku()

    private fun hasAnyBackendSetUp() = hasSystemService() || isSetUp()

    /**
     * Not running: waiting to start, or not set up. Set up by a GitHub build
     * but not past the Play build's disclosure counts as not set up, so the
     * Play build shows Set up, behind the disclosure.
     */
    private fun idleState(): State = if (consented() && isSetUp()) State.Waiting else State.NotSetUp

    private fun prefs() = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** The user picked Wireless debugging: root and Shizuku are no longer tried first. */
    fun useWirelessDebugging() {
        prefs().edit {
            putBoolean(ROOT, false)
            putBoolean(SHIZUKU, false)
        }
    }

    /**
     * Sets Elevated up through root, as the user asked (instead of pairing
     * Wireless debugging). The root manager asks once; after that Elevated
     * starts by itself, also after a restart and away from Wi-Fi. The helper
     * still runs as the shell user, with the same permissions either way.
     */
    suspend fun setUpWithRoot(): Boolean = withContext(Dispatchers.IO) {
        if (!consented()) return@withContext false
        if (!isRootAvailable()) return@withContext false
        setHeld(false)
        val started = lock.withLock {
            if (input != null && !rootActive) stopLocked()
            if (input != null) return@withLock true
            dropKeptHelperLocked()
            _state.value = State.Starting
            tryStartWithRootLocked()
        }
        prefs().edit {
            putBoolean(ROOT, started)
            if (started) putBoolean(SHIZUKU, false)
        }
        if (started) {
            cancelRetry()
        } else {
            _state.value = State.Failed(rootFailure)
        }
        started
    }

    /**
     * Sets Elevated up through Shizuku, as the user asked: Shizuku asks once
     * whether NectarLink may use it, and from then on Elevated starts through
     * it whenever Shizuku runs. The helper runs as the shell user, as through
     * Wireless debugging, also when Shizuku runs as root ([RootToShell]).
     */
    suspend fun setUpWithShizuku(): Boolean = withContext(Dispatchers.IO) {
        if (!consented()) return@withContext false
        ShizukuElevated.requestPermission()?.let { problem ->
            _state.value = State.Failed(reasonFor(problem))
            return@withContext false
        }
        prefs().edit {
            putBoolean(SHIZUKU, true)
            putBoolean(ROOT, false)
        }
        setHeld(false)
        val started = lock.withLock {
            if (input != null && !shizukuActive) stopLocked()
            if (input != null) return@withLock true
            _state.value = State.Starting
            tryStartWithShizukuLocked()
        }
        if (started) cancelRetry()
        started
    }

    fun init(context: Context) {
        this.context = context.applicationContext
        // Android starts the app for its notification listener and Assist too,
        // also after a force stop (#922): Elevated starts with the connection
        // service, not with the app, and stays stopped if it was stopped.
        held = prefs().getBoolean(HELD, false) ||
            !app.nectarlink.android.ui.Preferences.isBackgroundServiceEnabled(this.context)
        if (hasSystemService(this.context)) {
            initSystemService()
        }
        watchWirelessDebugging()
        // Shizuku's service comes after the app on a boot, and again whenever
        // it's restarted: start then, if Elevated goes through it.
        runCatching {
            ShizukuElevated.watch {
                if (usesShizuku() && !held && !running && !BankingPause.isPaused(context)) scope.launch { start() }
            }
        }.onFailure { Log.i(TAG, "can't watch for Shizuku", it) }
        scope.launch(Dispatchers.IO) {
            // Not before its disclosure in the Play build: a Play install over
            // a GitHub one keeps the GitHub one's setup, and shows Set up then.
            if (consented() && hasAnyBackendSetUp()) {
                _state.value = State.Waiting
                if (!held) start()
            }
            // Stopped on purpose while the app wasn't running: a helper Shizuku kept goes too.
            if (held) lock.withLock { dropKeptHelperLocked() }
        }
    }

    private fun initSystemService() {
        val client = NectarlinkServiceClient(context, requireSystemApp = true)
        serviceClient = client
        scope.launch {
            client.clipboardEvents.collect { event ->
                if (event.isSensitive) {
                    onSensitiveCopied(event.text, 0L)
                } else {
                    onClipboardChanged(event.text, event.html, 0L)
                }
            }
        }
        scope.launch {
            client.inputBlockedEvents.collect {
                inputRefusal.blocked()
                onInputBlocked()
            }
        }
        scope.launch {
            client.state.collect { conn ->
                when (conn) {
                    is NectarlinkServiceClient.ConnectionState.Connected -> {
                        inputRefusal.helperStarted()
                        serviceStatus = conn.status
                        callAudioSupported = conn.status.callAudioSupported || input != null
                        _state.value = if (input != null || romServiceHasAllCapabilities()) {
                            State.Running
                        } else if (isSetUp()) {
                            State.Waiting
                        } else {
                            State.NotSetUp
                        }
                        cancelRetry()
                        notifyChange()
                        scope.launch(Dispatchers.IO) {
                            client.provisionAppPermissions(context.packageName)
                            if (screenOffRequested &&
                                conn.status.hasCapability(NectarlinkServiceContract.CAP_DISPLAY_POWER)
                            ) {
                                client.setScreenOff(true)
                            }
                            notifyChange()
                        }
                    }
                    is NectarlinkServiceClient.ConnectionState.Rejected -> {
                        serviceStatus = null
                        callAudioSupported = false
                        if (input == null) {
                            _state.value = idleState()
                        }
                        notifyChange()
                    }
                    NectarlinkServiceClient.ConnectionState.Disconnected,
                    NectarlinkServiceClient.ConnectionState.Unavailable -> {
                        val wasRunning = _state.value == State.Running
                        serviceStatus = null
                        callAudioSupported = false
                        if (input == null && (wasRunning || !isSetUp())) {
                            _state.value = idleState()
                        }
                        notifyChange()
                        if (!held && hasSystemService() && !running) scheduleRetry()
                    }
                    NectarlinkServiceClient.ConnectionState.Connecting -> Unit
                }
            }
        }
    }

    // ---- Staying in sync ----
    //
    // Wireless debugging turns itself off when Wi-Fi drops or changes, and
    // comes back (NectarLink turns it on, or the user does) a moment after
    // the new network is up. The helper runs on through that with USB debugging
    // on; without it Android stops adbd, and everything adbd started. Then
    // it has to start again. A single attempt on the network change is
    // usually too early, so Elevated retries with a backoff while the phone
    // is on Wi-Fi, and starts right away when wireless debugging turns on.

    private var retryJob: Job? = null
    /** How soon to try again, also after a helper that ended soon after it started (#1272). */
    private val restarts by lazy { HelperRestarts(RETRY_MS) }
    /** A start over USB waiting out [HelperRestarts.holdOffLeft], see [startOverUsb]. */
    private var usbStartJob: Job? = null
    /** Whether the running helper was started by a PC over USB. */
    @Volatile private var usbHelper = false
    /** When a helper a PC started over USB ended with the cable still in ([ElevatedPaths.inUsbGrace]). */
    @Volatile private var usbEndedAt: Long? = null

    private fun now() = android.os.SystemClock.uptimeMillis()

    /** A cable to a PC with USB debugging on ([AdbState.usbCableToPc]). */
    private fun usbCable(): Boolean = AdbState.usbCableToPc(context)

    /**
     * The running helper ended by itself: it counts toward waiting
     * longer before the next start when it ran only briefly, and one a PC started
     * over a cable still in holds Wireless debugging back for a while.
     */
    private fun helperEnded() {
        restarts.down(now())
        if (usbHelper && usbCable()) usbEndedAt = now()
        usbHelper = false
    }

    /**
     * Stopped on purpose (the connection service was turned off): retries and
     * network changes leave it stopped until something calls [start] again.
     */
    @Volatile private var held = false

    private fun setHeld(value: Boolean) {
        held = value
        if (prefs().getBoolean(HELD, false) != value) prefs().edit { putBoolean(HELD, value) }
        if (value) disarmWatchdog()
    }

    private val wirelessGuard by lazy {
        WirelessDebuggingGuard(
            object : WirelessDebuggingGuard.Store {
                override var approved: List<String>
                    get() = prefs().getString(WIRELESS_NETWORKS, "").orEmpty().split(',').filter { it.isNotEmpty() }
                    set(value) = prefs().edit { putString(WIRELESS_NETWORKS, value.joinToString(",")) }
                override var declined: Map<String, Long>
                    get() = WirelessDebuggingGuard.decodeDeclined(prefs().getString(WIRELESS_DECLINED, ""))
                    set(value) = prefs().edit { putString(WIRELESS_DECLINED, WirelessDebuggingGuard.encodeDeclined(value)) }
            },
        )
    }

    /**
     * The network changed: try now, and keep trying from a short delay. A helper
     * that runs keeps running however it was started: Wi-Fi coming or going
     * while it runs over USB changes nothing (#1272).
     */
    fun onNetworkChanged() {
        // A network Elevated knows may be tried once more after each join.
        if (::context.isInitialized) wirelessGuard.networkChanged()
        val holdingOff = restarts.holdsOff(now())
        if (!ElevatedPaths.startsOnNetworkChange(helperRunning, held, holdingOff)) {
            // A helper that kept ending is waited out: a retry starts it then.
            if (holdingOff && retryJob == null) scheduleRetry()
            return
        }
        restarts.networkChanged()
        scope.launch { start() }
    }

    /**
     * Starts when someone turns Wireless debugging on, and takes it going off
     * while Elevated wanted it (Cancel on Android's prompt, or switched off by
     * hand) as a no for that network ([WirelessDebuggingGuard]).
     */
    private fun watchWirelessDebugging() {
        wirelessGuard.seen(global(ADB_WIFI))
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                val on = global(ADB_WIFI)
                val wasRunning = helperRunning
                val network = wifiNetwork()
                when (wirelessGuard.onChanged(on, quiet = held || BankingPause.isPaused(context))) {
                    WirelessDebuggingGuard.Change.None -> Unit
                    WirelessDebuggingGuard.Change.TurnedOn -> {
                        wirelessGuard.turnedOnBySomeoneElse(network)
                        if (!running) onNetworkChanged()
                    }
                    WirelessDebuggingGuard.Change.MaybeDeclined -> scope.launch {
                        // Android turns it off when the Wi-Fi drops or changes too: look
                        // again once the network has settled.
                        delay(DECLINE_SETTLE_MS)
                        val declined = wirelessGuard.confirmDecline(
                            networkThen = network,
                            networkNow = wifiNetwork(),
                            stillOff = !global(ADB_WIFI),
                            wasRunning = wasRunning,
                            developerOptions = global(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED),
                        )
                        if (declined) {
                            Log.i(TAG, "wireless debugging was turned off: not turning it on again on this network")
                            if (!running) cancelRetry()
                        } else if (!running && !held) {
                            // Not a no: retries held back while this was decided go on.
                            scheduleRetry()
                        }
                    }
                }
            }
        }
        runCatching {
            context.contentResolver.registerContentObserver(Settings.Global.getUriFor(ADB_WIFI), false, observer)
        }.onFailure { Log.i(TAG, "can't watch wireless debugging", it) }
    }

    /**
     * Tries again later, while it can still work: set up, not running, on Wi-Fi (or through
     * system service, root, Shizuku, or a cable to a PC). Each try waits longer, and so does
     * each helper in a row that ended soon after it started ([HelperRestarts]).
     */
    private fun scheduleRetry() {
        if (held || !consented() || !hasAnyBackendSetUp() || running || (!hasSystemService() && BankingPause.isPaused(context))) return
        val withoutWifi = hasSystemService() || usesRoot() ||
            (usesShizuku() && ShizukuElevated.allowed()) || keptHelper() != null || usbCable()
        if (!withoutWifi && !onWifi()) return
        // Off, and not Elevated's to turn on here: retrying can't work. It starts
        // when the user turns it on, the network changes, or they tap Try again.
        if (!withoutWifi && paired() && !wirelessDebuggingOn() && !mayTurnOnWirelessDebugging()) return
        val wait = restarts.nextWait()
        retryJob?.cancel()
        retryJob = scope.launch {
            delay(wait)
            // So the attempt can schedule the next one without cancelling itself.
            retryJob = null
            if (!held) start()
        }
    }

    /**
     * Whether Elevated, not running now, may start without anyone doing anything: what a picture
     * that ended with its helper waits for (`CableReturn`). The same ways as [scheduleRetry]'s.
     */
    fun startsByItself(): Boolean {
        if (!::context.isInitialized || held || !consented() || BankingPause.isPaused(context)) return false
        if (hasSystemService() || usesRoot() || (usesShizuku() && ShizukuElevated.allowed())) return true
        if (keptHelper() != null || usbCable()) return true
        return paired() && onWifi() && (wirelessDebuggingOn() || mayTurnOnWirelessDebugging())
    }

    /** No retry waiting. A helper that ended early is still waited out next time ([HelperRestarts]). */
    private fun cancelRetry() {
        retryJob?.cancel()
        retryJob = null
        restarts.retriesDone()
    }

    /** Whether a global setting is 1; false when it can't be read. */
    private fun global(name: String): Boolean =
        runCatching { Settings.Global.getInt(context.contentResolver, name, 0) == 1 }.getOrDefault(false)

    /**
     * The Wi-Fi network the phone is on, or null when it isn't on one: its
     * [ReconnectPolicy.fingerprint], and its access point when Android gives
     * the BSSID (only with location access since Android 9, which NectarLink
     * doesn't ask for). A VPN on top doesn't hide it: Wireless debugging
     * follows the Wi-Fi.
     */
    @Suppress("DEPRECATION")
    private fun wifiNetwork(): WirelessDebuggingGuard.WifiId? = runCatching {
        val connectivity = context.getSystemService(ConnectivityManager::class.java) ?: return null
        (listOfNotNull(connectivity.activeNetwork) + connectivity.allNetworks).firstNotNullOfOrNull { network ->
            val caps = connectivity.getNetworkCapabilities(network) ?: return@firstNotNullOfOrNull null
            if (!caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
                return@firstNotNullOfOrNull null
            }
            val fingerprint = connectivity.getLinkProperties(network)?.let(ReconnectPolicy::fingerprint)
                ?: return@firstNotNullOfOrNull null
            val bssid = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                (caps.transportInfo as? android.net.wifi.WifiInfo)?.bssid
            } else {
                context.applicationContext.getSystemService(android.net.wifi.WifiManager::class.java)?.connectionInfo?.bssid
            }
            WirelessDebuggingGuard.WifiId(fingerprint, WirelessDebuggingGuard.accessPoint(bssid))
        }
    }.getOrNull()

    /** Whether wireless debugging is on; on when the setting can't be read. */
    private fun wirelessDebuggingOn(): Boolean =
        runCatching { Settings.Global.getInt(context.contentResolver, ADB_WIFI, 1) == 1 }.getOrDefault(true)

    private fun onWifi(): Boolean = runCatching {
        val connectivity = context.getSystemService(ConnectivityManager::class.java)
        connectivity.getNetworkCapabilities(connectivity.activeNetwork)
            ?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
    }.getOrDefault(false)

    /** Drops the connection to adbd; the next start makes a fresh one. */
    private fun discardConnection() {
        runCatching { adb?.close() }
        adb = null
    }

    private fun paired() = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(PAIRED, false)

    /** The phone's own adbd, as NectarLink. */
    private class Connection(context: Context) : AbsAdbConnectionManager() {
        private val key = AdbKey.load(context.noBackupFilesDir.resolve("adb"))

        init {
            setApi(Build.VERSION.SDK_INT)
            setHostAddress(LoopbackAdb.HOST)
            setTimeout(CONNECT_MS, java.util.concurrent.TimeUnit.MILLISECONDS)
        }

        override fun getPrivateKey() = key.privateKey
        override fun getCertificate() = key.certificate
        override fun getDeviceName() = "Nectarlink"
    }

    // ---- Pairing ----

    /**
     * Pairs with the code wireless debugging shows ("Pair device with
     * pairing code"; the dialog must still be open), then starts.
     */
    suspend fun pair(code: String): Boolean = withContext(Dispatchers.IO) {
        if (!consented()) return@withContext false
        lock.withLock {
            _state.value = State.Starting
            val paired = if (LoopbackAdb.preferred()) {
                pairOverLoopback(code.trim())
            } else {
                val port = discover(AdbMdns.SERVICE_TYPE_TLS_PAIRING)
                if (port == null) {
                    null
                } else {
                    runCatching { connection().pair("127.0.0.1", port, code.trim()) }.getOrElse {
                        Log.w(TAG, "pairing failed", it)
                        false
                    }
                }
            }
            if (paired == null) {
                _state.value = State.Failed(Reason.NoPairingDialog)
                return@withContext false
            }
            if (!paired) {
                _state.value = State.Failed(Reason.WrongCode)
                return@withContext false
            }
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(PAIRED, true) }
        }
        start()
    }

    /**
     * Connects to what listens on [port] of this phone and checks that it's
     * wireless debugging ([AdbGate]) and that it runs commands as this phone's
     * shell ([ShellCheck]); only then is anything started through it. Leaves
     * no connection open otherwise. adbd not knowing this phone any more goes
     * to the caller.
     */
    private fun connectToShell(port: Int): Boolean {
        discardConnection()
        val adb = connection()
        val gate = AdbGate(port)
        val shell = try {
            gate.start()
            within(CONNECT_MS, giveUp = { gate.close() }) { adb.connect(LoopbackAdb.HOST, gate.port) } &&
                ShellCheck.onThisPhone(context) { run(adb, it) }.passes().also { ShellCheck.log(TAG, it) } != null
        } catch (e: AdbPairingRequiredException) {
            gate.close()
            discardConnection()
            throw e
        } catch (e: Exception) {
            Log.i(TAG, "no wireless debugging on port $port", e)
            false
        }
        if (!shell) {
            gate.close()
            discardConnection()
        }
        return shell
    }

    /**
     * Connects to wireless debugging found on 127.0.0.1 (Android 17 and later,
     * see [LoopbackAdb], and earlier when mDNS finds nothing), waiting a moment
     * for it to start listening.
     */
    private suspend fun connectOverLoopback(): Boolean {
        // With wireless debugging off nothing listens: no need to look through
        // every port for 10 seconds on each retry.
        if (!wirelessDebuggingOn()) return false
        val started = now()
        while (true) {
            val ports = LoopbackAdb.connectPorts(LoopbackAdb.openPorts())
            if (LoopbackAdb.firstThatIs(ports) { now() - started < CONNECT_ANY_MS && connectToShell(it) }) return true
            if (now() - started >= CONNECT_MS) return false
            delay(LOOPBACK_RETRY_MS)
        }
    }

    /**
     * Connects to wireless debugging found with mDNS, or else on 127.0.0.1:
     * some phones and networks never answer the lookup (#147), and adbd
     * listens on this phone either way. A pairing adbd forgot is still
     * reported, so the user is asked to pair again.
     */
    private suspend fun connectFoundOrLoopback(): Boolean =
        LoopbackAdb.foundOrLoopback(
            found = { discover(AdbMdns.SERVICE_TYPE_TLS_CONNECT)?.let(::connectToShell) ?: throw java.io.IOException("nothing announced") },
            loopback = { connectOverLoopback() },
            onMissed = { Log.i(TAG, "wireless debugging wasn't found on the network; trying this phone directly", it) },
        )

    /**
     * Pairs through the pairing port found on 127.0.0.1: any listening port
     * that isn't adbd's connection port. `null` when there is none (the
     * pairing dialog isn't open).
     */
    private suspend fun pairOverLoopback(code: String): Boolean? {
        val deadline = System.currentTimeMillis() + DISCOVERY_MS
        while (true) {
            val open = LoopbackAdb.openPorts()
            val connectPorts = LoopbackAdb.connectPorts(open)
            val helperPort = helper?.first
            val candidates = open.filter { it !in connectPorts && it != helperPort }
            if (candidates.isNotEmpty()) {
                return LoopbackAdb.anySucceeds(candidates, PAIR_MS) { port -> pairOnPort(port, code) }
            }
            if (System.currentTimeMillis() >= deadline) return null
            delay(LOOPBACK_RETRY_MS)
        }
    }

    /**
     * One pairing attempt on a connection of its own: the library holds a lock
     * while pairing, with no timeout, so a port that never answers would block
     * every attempt sharing that connection.
     */
    private fun pairOnPort(port: Int, code: String): Boolean =
        runCatching { Connection(context).pair(LoopbackAdb.HOST, port, code) }.getOrElse {
            Log.i(TAG, "no pairing on port $port", it)
            false
        }

    /** The port a wireless debugging service is announced on, if it shows up soon. */
    private suspend fun discover(service: String): Int? {
        val found = CompletableDeferred<Int>()
        val mdns = AdbMdns(context, service) { _: InetAddress?, port: Int -> if (port > 0) found.complete(port) }
        mdns.start()
        return try {
            withTimeoutOrNull(DISCOVERY_MS) { found.await() }
        } finally {
            mdns.stop()
        }
    }

    private fun connection(): Connection = adb ?: Connection(context).also { adb = it }

    // ---- Starting ----

    /** The token for one helper, new each time one is started ([HelperProof]). */
    private fun newToken(): String = ByteArray(24).also(SecureRandom()::nextBytes).joinToString("") { "%02x".format(it) }

    /** Connects and starts the input helper (when set up; again after it stopped). */
    suspend fun start(): Boolean = withContext(Dispatchers.IO) {
        if (app.nectarlink.android.ui.Preferences.isAppQuit(context)) return@withContext false
        // The Play build: never before the user accepted Elevated's disclosure (see [consented]).
        if (!consented()) return@withContext false
        setHeld(false)
        if (hasSystemService()) {
            val client = serviceClient
            if (client != null) {
                val connected = if (client.isConnected) {
                    true
                } else {
                    lock.withLock {
                        if (client.isConnected) return@withLock true
                        if (client.state.value is NectarlinkServiceClient.ConnectionState.Rejected) {
                            client.disconnect()
                        }
                        _state.value = State.Starting
                        client.connect()
                    }
                }
                if (connected) {
                    cancelRetry()
                    if (romServiceHasAllCapabilities() || !isSetUp()) {
                        return@withContext true
                    }
                } else if (!isSetUp() && !BankingPause.isPaused(context)) {
                    // Service refused or is off and user hasn't configured normal Elevated yet;
                    // still allow USB auto-start if plugged in.
                    val usbStarted = lock.withLock { running || startOverUsbLocked() }
                    if (usbStarted) {
                        cancelRetry()
                        return@withContext true
                    }
                    if (client.state.value !is NectarlinkServiceClient.ConnectionState.Rejected) {
                        _state.value = State.NotSetUp
                        scheduleRetry()
                    } else {
                        _state.value = State.NotSetUp
                    }
                    return@withContext false
                }
            }
        }
        // Paused for a banking app: debugging stays off until it's over
        // (BankingPause starts Elevated again then).
        if (BankingPause.isPaused(context)) {
            if (!running) {
                _state.value = State.Waiting
                lock.withLock { dropKeptHelperLocked() }
            }
            return@withContext false
        }
        val started = lock.withLock {
            if (app.nectarlink.android.ui.Preferences.isAppQuit(context)) return@withLock false
            if (input != null) return@withLock true
            // Started another way now: a kept helper from a different method goes.
            val expectedMethod = expectedKeptMethod()
            if (keptHelper() != null && keptMethod() != expectedMethod) dropKeptHelperLocked()
            _state.value = State.Starting
            // One that still runs comes before any start, also with a cable in: a helper the PC
            // starts ends with the cable, and away from Wi-Fi nothing could follow it (#1791).
            if (expectedMethod != null && reconnectToKeptHelperLocked(expectedMethod)) return@withLock true
            // A cable to a PC comes before Wireless debugging, and for a while after a
            // helper the PC started ended, Wireless debugging isn't tried at all (#1272).
            val paths = ElevatedPaths.order(
                root = usesRoot(),
                shizuku = usesShizuku(),
                paired = paired(),
                usbCable = usbCable(),
                usbGrace = ElevatedPaths.inUsbGrace(usbEndedAt, now()),
            )
            for (path in paths) {
                val outcome = when (path) {
                    ElevatedPaths.Path.Root -> tryStartWithRootLocked().takeIf { it }
                    ElevatedPaths.Path.Shizuku -> tryStartWithShizukuLocked().takeIf { it }
                    ElevatedPaths.Path.Usb -> startOverUsbLocked().takeIf { it }
                    ElevatedPaths.Path.WirelessDebugging -> startOverWirelessDebuggingLocked()
                }
                if (outcome != null) return@withLock outcome
            }
            if (!paired()) {
                // Through Shizuku, the state says why it didn't start, or that it waits for Shizuku.
                if (!usesShizuku()) _state.value = State.NotSetUp
            } else {
                _state.value = State.Waiting
            }
            false
        }
        when {
            started -> cancelRetry()
            _state.value.let { it == State.Waiting || it == State.Failed(Reason.Other) } -> scheduleRetry()
        }
        started
    }

    /**
     * Starts through this phone's own Wireless debugging, turning it on when Elevated
     * may. Returns true once the helper runs; false when nothing else should be tried
     * (adbd forgot the pairing, or the helper didn't start), with the state saying
     * why; null when Wireless debugging isn't reachable.
     */
    private suspend fun startOverWirelessDebuggingLocked(): Boolean? {
        turnOnWirelessDebugging()
        // A connection from before is stale once the helper stopped
        // (wireless debugging went off with the old network): start fresh.
        discardConnection()
        val connected = try {
            if (LoopbackAdb.preferred()) connectOverLoopback() else connectFoundOrLoopback()
        } catch (e: AdbPairingRequiredException) {
            // adbd forgot us (the user revoked the authorizations).
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(PAIRED, false) }
            _state.value = State.Failed(Reason.NotPaired)
            return false
        } catch (e: Exception) {
            Log.i(TAG, "wireless debugging isn't reachable", e)
            false
        }
        if (!connected) {
            discardConnection()
            return null
        }
        return runCatching { launch(connection()) }.onFailure {
            Log.w(TAG, "the input helper didn't start", it)
            stopLocked()
            discardConnection()
            _state.value = State.Failed(Reason.Other)
        }.isSuccess.also { launched ->
            // Android allows Wireless debugging here: Elevated may turn it on here again.
            if (launched) wirelessGuard.worked(wifiNetwork())
        }
    }

    /**
     * Starts [InputServer] through `su` (Magisk, KernelSU, APatch), without
     * Wireless debugging. It runs as the shell user, as through Wireless
     * debugging: root only starts it. A root manager that can't switch to
     * that user fails here rather than run the helper as root. Leaves why it
     * failed in [rootFailure].
     */
    private fun tryStartWithRootLocked(): Boolean {
        if (!isRootAvailable()) return false
        if (reconnectToKeptHelperLocked(METHOD_ROOT)) return true
        rootFailure = Reason.RootDenied
        val su = when (val choice = rootShell()) {
            is RootShell.Choice.Use -> choice
            is RootShell.Choice.NotShell -> {
                Log.i(TAG, "root can't start the helper as the shell user (it runs commands as uid ${choice.uid})")
                return false
            }
            RootShell.Choice.NotAllowed -> {
                Log.i(TAG, "root didn't run NectarLink's command: not allowed, or no su it can run")
                return false
            }
        }
        grants().forEach { grant ->
            val answer = runSu(su.su, grant)
            if (answer?.exit != 0) Log.i(TAG, "root: \"$grant\" didn't work: ${answer?.let { it.err.ifBlank { it.out }.trim() } ?: "su couldn't be run"}")
        }
        // What the helper says on stderr, to tell a socket it couldn't open from anything else.
        val said = java.util.Collections.synchronizedList(mutableListOf<String>())
        var errors: Thread? = null
        return runCatching {
            val token = newToken()
            val apk = context.applicationInfo.sourceDir
            val cmd = "trap '' HUP; CLASSPATH=$apk exec app_process /system/bin ${InputServer::class.java.name} $token ${InputServer.STAY}"
            val proc = ProcessBuilder(su.su + listOf("-c", cmd)).start()
            rootProcess = proc
            // The helper reports what fails (a screen it can't capture) on
            // stderr. Read it, so it reaches the log and a full pipe never
            // stalls the helper.
            errors = Thread {
                runCatching {
                    proc.errorStream.bufferedReader().lineSequence().forEach { line ->
                        Log.i(TAG, "root-helper: $line")
                        if (said.size < SAID_KEPT) said += line
                    }
                }
            }.apply { isDaemon = true }.also { it.start() }
            val output = proc.inputStream.bufferedReader()
            val first = within(READY_MS, giveUp = { proc.destroyForcibly() }) { output.readLine().orEmpty() }
            val port = first.removePrefix("ready ").toIntOrNull()
            check(first.startsWith("ready ") && port != null) {
                "root helper said ${first.ifEmpty { "nothing" }}"
            }
            rootActive = true
            connectSocketLocked(port, token)
            keepHelper(ShizukuShellRules.KeptHelper(ShizukuShellRules.serviceVersion(context), port, token), METHOD_ROOT)
            Thread {
                runCatching { output.lineSequence().forEach { line -> Log.d(TAG, "root-helper: $line") } }
                if (rootProcess === proc) {
                    input = null
                    helper = null
                    rootActive = false
                    runCatching { socket?.close() }
                    if (_state.value == State.Running) _state.value = State.Waiting
                    notifyChange()
                    scheduleRetry()
                }
            }.start()
            Log.i(TAG, "started through root (${su.form.label})")
            true
        }.onFailure {
            Log.i(TAG, "the helper didn't start through root (${su.form.label})", it)
            runCatching { rootProcess?.destroyForcibly() }
            rootProcess = null
            rootActive = false
            // The helper has ended: what it said is all in.
            errors?.join(SAID_WAIT_MS)
            if (RootShell.missingGroups(synchronized(said) { said.toList() }, su.inet)) {
                Log.i(TAG, "the root manager gives the shell user no groups, so the helper can't open its socket: Magisk 26 or newer gives them")
                rootFailure = Reason.RootNoGroups
            }
            // Asked again next time: root may have been taken away, or the root manager updated.
            rootSu = null
        }.getOrDefault(false)
    }

    /**
     * Starts [InputServer] through Shizuku ([ShizukuElevated]). Leaves the
     * state saying why when it can't: Shizuku not running (it waits for it),
     * not allowed, or running as root with no way to the shell user from there.
     */
    private suspend fun tryStartWithShizukuLocked(): Boolean {
        if (reconnectToKeptHelperLocked(METHOD_SHIZUKU)) return true
        val token = newToken()
        val port = ShizukuElevated.startHelper(context, grants(), token).getOrElse { e ->
            val problem = (e as? ShizukuElevated.ShizukuProblem)?.problem
            if (problem == null) Log.i(TAG, "the helper didn't start through Shizuku", e)
            _state.value = when (problem) {
                ShizukuElevated.Problem.NotRunning -> State.Waiting
                null -> State.Failed(Reason.Other)
                else -> State.Failed(reasonFor(problem))
            }
            return false
        }
        return runCatching {
            shizukuActive = true
            connectSocketLocked(port, token)
            keepHelper(ShizukuShellRules.KeptHelper(ShizukuShellRules.serviceVersion(context), port, token), METHOD_SHIZUKU)
            ShizukuElevated.helperReached()
            Log.i(TAG, "started through Shizuku")
            true
        }.getOrElse {
            Log.w(TAG, "the helper started through Shizuku didn't answer", it)
            shizukuActive = false
            ShizukuElevated.stop(context)
            _state.value = State.Failed(Reason.Other)
            false
        }
    }

    /** The helper kept running across app restarts, as saved when it started; null when there's none. */
    private fun keptHelper(): ShizukuShellRules.KeptHelper? =
        ShizukuShellRules.KeptHelper.decode(prefs().getString(KEPT_HELPER, null))

    /** Which method started [keptHelper]; defaults to Shizuku for helpers saved before #1165. */
    private fun keptMethod(): String =
        prefs().getString(KEPT_HELPER_METHOD, null) ?: METHOD_SHIZUKU

    private fun expectedKeptMethod(): String? = when {
        usesRoot() -> METHOD_ROOT
        usesShizuku() -> METHOD_SHIZUKU
        paired() -> METHOD_WIRELESS
        else -> null
    }

    private fun keepHelper(kept: ShizukuShellRules.KeptHelper?, method: String? = null) = prefs().edit {
        if (kept == null) {
            remove(KEPT_HELPER)
            remove(KEPT_HELPER_METHOD)
        } else {
            putString(KEPT_HELPER, kept.encode())
            if (method != null) putString(KEPT_HELPER_METHOD, method)
        }
    }

    /**
     * Reconnects to the helper kept running while Android ended the app and
     * started it again (#1246, #1165), when it matches [expectedMethod], is
     * this install's, and proves it's ours.
     */
    private fun reconnectToKeptHelperLocked(expectedMethod: String): Boolean {
        val kept = keptHelper() ?: return false
        if (keptMethod() != expectedMethod) return false
        if (!kept.isFrom(ShizukuShellRules.serviceVersion(context))) {
            dropKeptHelperLocked()
            return false
        }
        return runCatching {
            shizukuActive = expectedMethod == METHOD_SHIZUKU
            rootActive = expectedMethod == METHOD_ROOT
            connectSocketLocked(kept.port, kept.token, kept = true)
            Log.i(TAG, "back on the helper kept running ($expectedMethod)")
            true
        }.getOrElse {
            Log.i(TAG, "the helper kept running ($expectedMethod) is gone", it)
            shizukuActive = false
            rootActive = false
            keepHelper(null)
            false
        }
    }

    /**
     * Stops a kept helper that this process isn't connected to: one from an
     * earlier install, or one Elevated no longer wants. It's told to stop
     * itself, and Shizuku ends its process when it was started there.
     */
    private fun dropKeptHelperLocked() {
        val wasShizuku = keptHelper() != null && keptMethod() == METHOD_SHIZUKU
        retireKeptHelper()
        if (wasShizuku) ShizukuElevated.stop(context)
    }

    /** Forgets the kept helper and tells it to stop, over a connection of its own. */
    private fun retireKeptHelper() {
        val kept = keptHelper() ?: return
        keepHelper(null)
        runCatching {
            HelperProof.open(kept.port, kept.token, "H", PROOF_MS).use { socket ->
                socket.getOutputStream().apply {
                    write("${InputServer.QUIT}\n".toByteArray(Charsets.UTF_8))
                    flush()
                }
            }
        }.onFailure {
            // Stopped, or left by an install before this one: that ends by itself, with its APK gone.
            Log.i(TAG, "the helper kept running had stopped", it)
        }
    }

    private fun reasonFor(problem: ShizukuElevated.Problem) = when (problem) {
        ShizukuElevated.Problem.NotRunning -> Reason.ShizukuNotRunning
        ShizukuElevated.Problem.Denied -> Reason.ShizukuDenied
        ShizukuElevated.Problem.Root -> Reason.ShizukuRoot
    }

    /** The way to the shell user that root answered to ([rootShell]), once it did. */
    @Volatile
    private var rootSu: RootShell.Choice.Use? = null

    /** Why root didn't start the helper the last time ([tryStartWithRootLocked]), for Set up to say. */
    @Volatile
    private var rootFailure = Reason.RootDenied

    /**
     * How to ask `su` for the shell user ([RootShell.find]): with the shell
     * user's groups, which Magisk 26+ and KernelSU take as -g and -G,
     * else plain `su 2000`, which leaves it in no group at all, so the helper
     * may not open its socket (no inet) or make a gamepad (no uhid). Through
     * the `su` on the PATH, or where root managers put theirs when it isn't
     * there. Each try goes to the log with what it gave back.
     */
    private fun rootShell(): RootShell.Choice {
        rootSu?.let { return it }
        val (choice, probes) = RootShell.find(RootShell.binaries(::fileExists)) { su -> runSu(su, RootShell.WHO_AM_I) }
        probes.forEach { Log.i(TAG, "root: $it") }
        if (choice is RootShell.Choice.Use) {
            if (!choice.inet) Log.i(TAG, "root gives the shell user no inet group: the helper may not open its socket")
            rootSu = choice
        }
        return choice
    }

    /**
     * Runs [command] through `su` with [su] as its arguments. Its exit code
     * (null when it didn't end in time) and its output and errors apart, so a
     * warning on stderr can't spoil the answer; null when `su` couldn't be
     * run at all (not there).
     */
    private fun runSu(su: List<String>, command: String): RootShell.Answer? {
        val process = try {
            ProcessBuilder(su + listOf("-c", command)).start()
        } catch (e: java.io.IOException) {
            return null
        }
        return runCatching {
            process.outputStream.close()
            // Read alongside, so a long answer can't fill the pipe and hold su up.
            val err = StringBuilder()
            val errors = Thread { runCatching { process.errorStream.bufferedReader().readText().let { synchronized(err) { err.append(it) } } } }
                .apply { isDaemon = true }.also { it.start() }
            val out = StringBuilder()
            val output = Thread { runCatching { process.inputStream.bufferedReader().readText().let { synchronized(out) { out.append(it) } } } }
                .apply { isDaemon = true }.also { it.start() }
            if (!process.waitFor(SU_WAIT_S, java.util.concurrent.TimeUnit.SECONDS)) {
                process.destroyForcibly()
                return@runCatching RootShell.Answer(null, "", "")
            }
            output.join(SAID_WAIT_MS)
            errors.join(SAID_WAIT_MS)
            RootShell.Answer(process.exitValue(), synchronized(out) { out.toString() }, synchronized(err) { err.toString() })
        }.getOrElse {
            process.destroyForcibly()
            RootShell.Answer(null, "", it.toString())
        }
    }

    /**
     * Whether Elevated turns Wireless debugging back on by itself when it finds it off,
     * on networks where it has worked before ([WirelessDebuggingGuard]). On unless the
     * user turned it off; then they turn it on themselves in Developer options. The
     * Play build starts with it off: turning a debugging interface on unasked is the
     * user's call there.
     */
    fun turnsOnWirelessDebugging(): Boolean =
        if (!::context.isInitialized) !BuildConfig.PLAY else prefs().getBoolean(TURN_ON_WIRELESS, !BuildConfig.PLAY)

    fun setTurnsOnWirelessDebugging(on: Boolean) {
        prefs().edit { putBoolean(TURN_ON_WIRELESS, on) }
        if (on) grantSecureSettings()
    }

    /**
     * Turns USB debugging on or off, as the user asked: with it on, Android keeps adbd, and the
     * helper it started, when the Wi-Fi drops (#1791). Turning Elevated off turns it off again
     * when it was turned on here ([giveBack]). False when NectarLink may not write it.
     */
    fun setUsbDebugging(on: Boolean): Boolean {
        val written = runCatching {
            Settings.Global.putInt(context.contentResolver, Settings.Global.ADB_ENABLED, if (on) 1 else 0)
        }.onFailure { Log.i(TAG, "can't change USB debugging", it) }.getOrDefault(false)
        if (written) {
            if (on) noteGiven(listOf(GiveBack.Shared.UsbDebugging)) else forgetGiven(GiveBack.Shared.UsbDebugging)
        }
        return written
    }

    /**
     * Whether the Elevated helper brings NectarLink back if the phone closes it
     * in the background (#1165). On by default once Elevated is set up: it does
     * nothing while the app runs normally, backs off up to a cap, and never
     * restarts after Quit or Force stop.
     */
    fun watchdogEnabled(): Boolean =
        if (!::context.isInitialized) true else prefs().getBoolean(WATCHDOG, true)

    fun setWatchdogEnabled(on: Boolean) {
        if (!::context.isInitialized) return
        prefs().edit { putBoolean(WATCHDOG, on) }
        syncWatchdog()
    }

    /**
     * Whether any device is paired, once the core has read them: with none, the helper leaves a
     * closed app closed. Kept, so a new process tells the helper right before its core is up.
     */
    fun setAnyPaired(any: Boolean) {
        if (!::context.isInitialized || prefs().getBoolean(ANY_PAIRED, true) == any) return
        prefs().edit { putBoolean(ANY_PAIRED, any) }
        syncWatchdog()
    }

    /**
     * Tells the running helper whether to watch and restart the app if its connection drops
     * (#1165), and whether to keep it unfrozen (#1784).
     */
    fun syncWatchdog() {
        val writer = input ?: return
        if (!::context.isInitialized) return
        send(writer, "${InputServer.WATCHDOG} ${if (watchdogArmedForHelper()) 1 else 0}")
        syncUnfrozen(writer)
    }

    /**
     * Whether the helper keeps this NectarLink unfrozen when asked ([KeepUnfrozen]). Only the main
     * user's: another one says nothing, or it would end what the main user's asked for.
     */
    private val keptUnfrozenHere: Boolean
        get() = mainUser && KeepUnfrozen.phoneNeedsIt(BackgroundAccess.detectOem(), Build.VERSION.SDK_INT)

    /** Asks the helper to keep this process unfrozen, on phones that need it ([KeepUnfrozen]). */
    private fun syncUnfrozen(writer: Writer) {
        if (!keptUnfrozenHere) return
        val wanted = staysConnected(settingEnabled = true)
        send(writer, InputServer.stayAwakeLine(if (wanted) android.os.Process.myPid() else 0))
    }

    /** Immediately tells the running helper not to restart the app, nor keep it unfrozen (called at the start of Quit). */
    fun disarmWatchdog() {
        val writer = input ?: return
        send(writer, "${InputServer.WATCHDOG} 0")
        if (keptUnfrozenHere) send(writer, InputServer.stayAwakeLine(0))
    }

    /**
     * Whether this NectarLink is the phone's main user's, not one in a work profile, a clone or
     * for a second user. The helper's clipboard and what it starts again are the main user's.
     */
    private val mainUser: Boolean get() = android.os.Process.myUid() / PER_USER_RANGE == 0

    private fun watchdogArmedForHelper(): Boolean = !usbHelper && mainUser && staysConnected(watchdogEnabled())

    /** Whether NectarLink is meant to stay connected in the background, and [settingEnabled]. */
    private fun staysConnected(settingEnabled: Boolean): Boolean = AppWatchdog.shouldArm(
        settingEnabled = settingEnabled,
        backgroundServiceEnabled = app.nectarlink.android.ui.Preferences.isBackgroundServiceEnabled(context),
        usbOnly = app.nectarlink.android.ui.Preferences.isUsbOnlyEnabled(context),
        appQuit = app.nectarlink.android.ui.Preferences.isAppQuit(context),
        held = held,
        bankingPaused = BankingPause.isPaused(context),
        anyPaired = prefs().getBoolean(ANY_PAIRED, true),
    )

    /**
     * Whether NectarLink needs WRITE_SECURE_SETTINGS: always outside Play; in the Play
     * build only for what the user turned on that writes them (Wireless debugging back
     * on, Assist on demand, Pause for banking apps).
     */
    private fun needsSecureSettings(): Boolean =
        !BuildConfig.PLAY || turnsOnWirelessDebugging() ||
            AssistOnDemand.isEnabled(context) || BankingPause.apps(context).isNotEmpty()

    /**
     * Gives NectarLink WRITE_SECURE_SETTINGS now, through the running helper, after the
     * user turned on something that needs it. Only the Play build waits for that (the
     * others get it when Elevated starts, [grants]); without the helper running it
     * comes at its next start.
     */
    fun grantSecureSettings(onGranted: () -> Unit = {}) {
        if (!BuildConfig.PLAY || !::context.isInitialized) return
        val granted = { context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED }
        if (granted()) return onGranted()
        if (!running) return
        runCommand(HelperAllowedCommands.SECURE_SETTINGS_GRANT)
        // The helper runs `pm grant` after the line goes out: what needs the permission
        // waits for it, rather than finding it missing straight away.
        scope.launch {
            if (SecureSettingsGrant.await(granted)) withContext(Dispatchers.Main) { onGranted() }
        }
    }

    /**
     * The Play build gives WRITE_SECURE_SETTINGS back through the helper once nothing
     * the user turned on writes secure settings ([SecureSettingsGrant.givesBack]).
     * Looked at as the helper starts rather than as a feature turns off, when it may
     * still be putting a setting back (Assist on again); the next start comes soon.
     */
    private fun giveBackSecureSettingsIfUnneeded() {
        val granted = context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED
        if (SecureSettingsGrant.givesBack(BuildConfig.PLAY, needsSecureSettings(), granted)) {
            runCommand(HelperAllowedCommands.SECURE_SETTINGS_REVOKE)
        }
    }

    /** Whether Elevated may turn Wireless debugging on now, on [network] ([WirelessDebuggingGuard]). */
    private fun mayTurnOnWirelessDebugging(network: WirelessDebuggingGuard.WifiId? = wifiNetwork()): Boolean =
        wirelessGuard.mayTurnOn(
            turnsOn = turnsOnWirelessDebugging(),
            canWrite = context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED,
            developerOptions = global(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED),
            network = network,
        )

    /** Wireless debugging back on, when NectarLink may (granted at the first start, and allowed here). */
    private fun turnOnWirelessDebugging() {
        runCatching {
            if (Settings.Global.getInt(context.contentResolver, ADB_WIFI, 0) == 1) return
            val network = wifiNetwork() ?: return
            if (!mayTurnOnWirelessDebugging(network)) return
            wirelessGuard.wroteOn(network)
            Settings.Global.putInt(context.contentResolver, ADB_WIFI, 1)
            Thread.sleep(1500) // adbd announces itself.
        }.onFailure { Log.i(TAG, "can't turn on wireless debugging", it) }
    }

    /**
     * The user tapped Try again: Elevated may turn Wireless debugging on once
     * more on this network, even where they said no or it never worked.
     */
    suspend fun tryAgain(): Boolean {
        if (::context.isInitialized) wirelessGuard.userAsked(wifiNetwork())
        restarts.reset()
        usbEndedAt = null
        return start()
    }

    /**
     * What the shell grants NectarLink once, before the helper starts (however it starts).
     * Notes what of it the user could have given in Android's settings but hadn't
     * ([noteGiven]), which the helper gives as it starts too ([InputServer.startGrants]).
     */
    private fun grants(): List<String> = buildList {
        val pkg = context.packageName
        val giving = mutableListOf<GiveBack.Shared>()
        // Turning wireless debugging back on later is NectarLink's to do (in the Play build,
        // only once the user turned on something that writes secure settings).
        if (needsSecureSettings() &&
            context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) != PackageManager.PERMISSION_GRANTED
        ) {
            // `pm grant` is for the main user unless it's told otherwise.
            val user = android.os.Process.myUid() / PER_USER_RANGE
            val whose = if (user == 0) "" else "--user $user "
            add("pm grant $whose$pkg ${Manifest.permission.WRITE_SECURE_SETTINGS}")
        }
        // Lets Telecom bind the calling companion: mute, speaker, hold and
        // the keypad from a PC.
        if (!CallCompanion.allowed(context) && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            add("appops set $pkg ${CallCompanion.OP_NAME} allow")
        }
        // Lets the notification listener read one-time codes in notifications
        // Android 15+ marks sensitive, and refreshes the listener registration
        // so NotificationManagerService updates its trusted-listener UID set.
        // Not in the Play build, which leaves that protection to Android: codes
        // sent by text still reach PCs through Messages.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            if (!BuildConfig.PLAY && !NotificationListener.canReadSensitive(context)) {
                // Written out here, in a branch the Play build doesn't have, so its code
                // carries no trace of the grant (android/scripts/check-store-build.py).
                add("appops set $pkg RECEIVE_SENSITIVE_NOTIFICATIONS allow")
            }
            if (NotificationListener.hasAccess(context)) {
                add("cmd notification allow_listener $pkg/${NotificationListener::class.java.name}")
            }
        }
        // Lets PCs toggle Do Not Disturb / silent mode and screen brightness without extra prompts.
        if (context.getSystemService(android.app.NotificationManager::class.java)?.isNotificationPolicyAccessGranted == false) {
            add("cmd notification allow_dnd $pkg")
            giving += GiveBack.Shared.DoNotDisturb
        }
        if (!Settings.System.canWrite(context)) {
            add("appops set $pkg WRITE_SETTINGS allow")
            giving += GiveBack.Shared.WriteSettings
        }
        // Pause for banking apps sees which app is in front; only for those using it.
        if (BuildConfig.BANKING_PAUSE && BankingPause.apps(context).isNotEmpty() && !BankingPause.hasUsageAccess(context)) {
            add("appops set $pkg GET_USAGE_STATS allow")
            giving += GiveBack.Shared.UsageAccess
        }
        noteGiven(giving)
    }

    /** Notes [given] as Elevated's to give back when the user turns it off ([giveBack]). */
    private fun noteGiven(given: Collection<GiveBack.Shared>) {
        if (given.isEmpty()) return
        val noted = prefs().getStringSet(GAVE, null).orEmpty()
        prefs().edit { putStringSet(GAVE, noted + given.map { it.key }) }
    }

    /** [given] is no longer Elevated's to give back. */
    private fun forgetGiven(given: GiveBack.Shared) {
        val noted = prefs().getStringSet(GAVE, null).orEmpty()
        if (given.key in noted) prefs().edit { putStringSet(GAVE, noted - given.key) }
    }

    /**
     * Gives back, through the running helper, what Elevated granted NectarLink
     * ([GiveBack.commands]): the user turned Elevated off. Each command waits for the
     * helper to say it ran, so the helper stops only after the last. True when the
     * helper was there for all of them (one that didn't work, such as an app-op an older
     * Android lacks, goes to the log); false without it, when nothing can run them: see [forget].
     */
    private suspend fun giveBack(): Boolean = withContext(Dispatchers.IO) {
        lock.withLock {
            val writer = input ?: return@withLock false
            val given = prefs().getStringSet(GAVE, null).orEmpty()
            if (keptUnfrozenHere && !ackedWriteTo(writer, GIVE_BACK_MS) { seq -> "CW $seq ${KeepUnfrozen.GIVE_BACK}" }) {
                Log.i(TAG, "the phone's own freezer didn't take NectarLink back")
            }
            for (cmd in GiveBack.commands(context.packageName, Build.VERSION.SDK_INT, given)) {
                if (!ackedWriteTo(writer, GIVE_BACK_MS) { seq -> "CW $seq $cmd" }) Log.i(TAG, "giving back didn't work: $cmd")
            }
            // The helper went away on the way: what's noted stays noted.
            val gaveBack = input === writer
            // After everything else: Android may end the helper with it, before it answers.
            if (gaveBack && GiveBack.Shared.UsbDebugging.key in given) {
                ackedWriteTo(writer, USB_DEBUGGING_OFF_MS) { seq -> "CW $seq ${GiveBack.USB_DEBUGGING_OFF}" }
            }
            gaveBack
        }
    }

    private fun launch(adb: Connection) {
        grants().forEach { grant ->
            // One that hangs or fails is asked for again at the next start; the helper gives most of them too.
            runCatching { run(adb, grant) }.onFailure { Log.i(TAG, "\"$grant\" didn't finish", it) }
        }
        val token = newToken()
        val apk = context.applicationInfo.sourceDir
        val command = "trap '' HUP; CLASSPATH=$apk exec app_process /system/bin ${InputServer::class.java.name} $token ${InputServer.STAY}"
        // The helper says "ready <port>" once it listens on loopback.
        val (stream, output, first) = within(READY_MS, giveUp = { adb.disconnect() }) {
            val stream = adb.openStream("shell:$command")
            val output = stream.openInputStream().bufferedReader()
            Triple(stream, output, output.readLine().orEmpty())
        }
        shell = stream
        val port = first.removePrefix("ready ").toIntOrNull()
        check(first.startsWith("ready ") && port != null) { "the helper said ${first.ifEmpty { "nothing" }}" }
        connectSocketLocked(port, token)
        keepHelper(ShizukuShellRules.KeptHelper(ShizukuShellRules.serviceVersion(context), port, token), METHOD_WIRELESS)
        // This connection to adbd ends when Wireless debugging goes off, which Android does each
        // time the Wi-Fi drops or changes. That isn't the helper ending (#1791): it goes on while
        // USB debugging keeps adbd running, and otherwise Android ends both. Its own connection
        // says which ([connectSocketLocked]).
        Thread {
            runCatching { output.lineSequence().forEach { line -> Log.d(TAG, "helper: $line") } }
            scope.launch {
                val ended = lock.withLock {
                    (shell === stream).also { if (it) { shell = null; discardConnection() } }
                }
                if (ended) {
                    Log.i(TAG, "the connection to Wireless debugging ended")
                    checkHelper()
                }
            }
        }.start()
    }

    /**
     * Connects to the helper listening on [port]; [overUsb] when a PC started it over USB,
     * [kept] when it ran before and may be the only one to be had ([HelperProof.reach]).
     */
    private fun connectSocketLocked(port: Int, token: String, overUsb: Boolean = false, kept: Boolean = false) {
        val open = { HelperProof.open(port, token, "H", PROOF_MS) }
        val local = if (kept) HelperProof.reach(open = open) else open()
        usbHelper = overUsb
        usbEndedAt = null
        restarts.up(now())
        helper = port to token
        _helperGeneration.incrementAndGet()
        _pointerTurn.incrementAndGet()
        socket = local
        val writer = OutputStreamWriter(local.outputStream, Charsets.UTF_8)
        input = writer
        inputRefusal.helperStarted()
        _state.value = State.Running
        if (screenOffRequested) send(writer, "P 0")
        send(writer, "W ${if (clipboardWatchWanted) 1 else 0}")
        send(writer, "${InputServer.WATCHDOG} ${if (watchdogArmedForHelper()) 1 else 0}")
        syncUnfrozen(writer)
        giveBackSecureSettingsIfUnneeded()
        compileIfUpdated()
        checkCallAudio()
        helperHeard = android.os.SystemClock.uptimeMillis()
        scope.launch {
            delay(HelperLiveness.AFTER_START_MS)
            if (socket === local) checkHelper()
        }
        Thread {
            runCatching {
                local.inputStream.bufferedReader().lineSequence().forEach { line ->
                    if (line.startsWith("SW ")) {
                        // `SW <seq> ok|fail`: how a messages change or a clipboard write went.
                        val (seq, result) = line.removePrefix("SW ").split(' ').takeIf { it.size == 2 } ?: return@forEach
                        seq.toLongOrNull()?.let { ackedWrites.remove(it) }?.complete(result == "ok")
                        helperHeard = android.os.SystemClock.uptimeMillis()
                        return@forEach
                    }
                    if (line.startsWith("CR\t")) {
                        // `CR\t<seq>\tempty|clip\t...`: one-shot clipboard read (#1315).
                        parseClipboardReadReply(line)?.let { (seq, result) ->
                            clipReads.remove(seq)?.complete(result)
                        }
                        helperHeard = android.os.SystemClock.uptimeMillis()
                        return@forEach
                    }
                    if (line.startsWith(CallAudio.SAYS)) {
                        // What happens to a call's sound, at info: the helper's own output
                        // doesn't reach this log on every phone or way of starting it (#1428).
                        Log.i(TAG, "helper: ${line.removePrefix(CallAudio.SAYS)}")
                        return@forEach
                    }
                    if (line.startsWith(InputServer.DIAG)) {
                        Log.i(TAG, "helper: ${line.removePrefix(InputServer.DIAG)}")
                        return@forEach
                    }
                    if (line.startsWith(InputServer.UNFROZEN)) {
                        KeepUnfrozen.State.of(line.removePrefix(InputServer.UNFROZEN))?.let { state ->
                            // The core writes it to the activity log a report shows, and to logcat with it.
                            runCatching { app.nectarlink.core.logKeptUnfrozen(state.word) }
                                .onFailure { Log.i(TAG, "keeping NectarLink unfrozen: ${state.word}") }
                        }
                        return@forEach
                    }
                    if (line.startsWith(CallAudio.ENDED)) {
                        val why = line.removePrefix(CallAudio.ENDED)
                        callAudioEnded.set(why)
                        Log.i(TAG, "the helper ended the call's sound: $why")
                        return@forEach
                    }
                    if (line.startsWith("FI ")) {
                        pointerStartReplies.offer(line)
                        return@forEach
                    }
                    if (line.startsWith("FP ")) {
                        pointerWhereReplies.offer(line)
                        return@forEach
                    }
                    if (line == InputServer.PICKUP) {
                        // Picking the phone up lights its screen, dark for a PC (#1424).
                        // Never in the Play build, whose helper doesn't say it.
                        if (!BuildConfig.PLAY) pickupSocket = local
                        notifyChange()
                        return@forEach
                    }
                    if (line == InputServer.LIT) {
                        // Picked up, or put to sleep, while dark: the helper won't darken it again.
                        screenOffRequested = false
                        onScreenLitHere()
                        return@forEach
                    }
                    if (app.nectarlink.android.mirror.ViewerTouches.helperSaid(line)) return@forEach
                    if (line == InputServer.VIEWER_REFUSED) {
                        app.nectarlink.android.mirror.PcInput.sayHere(context)
                        return@forEach
                    }
                    if (line == "BLOCKED") {
                        inputRefusal.blocked()
                        onInputBlocked()
                    }
                    if (line.startsWith(HelperClipboard.CLIP_IMAGE_PREFIX) ||
                        line.startsWith(HelperClipboard.CLIP_IMAGE_LARGE_PREFIX)
                    ) {
                        parseClipboardImageEvent(line)?.let(onClipboardImageChanged)
                        return@forEach
                    }
                    if (line.startsWith("CLIP\t")) {
                        val parts = line.split('\t')
                        val b64Text = parts.getOrNull(1).orEmpty()
                        val b64Html = parts.getOrNull(2).orEmpty()
                        val text = runCatching {
                            String(android.util.Base64.decode(b64Text, android.util.Base64.DEFAULT), Charsets.UTF_8)
                        }.getOrDefault("")
                        val html = if (b64Html.isNotEmpty()) {
                            runCatching {
                                String(android.util.Base64.decode(b64Html, android.util.Base64.DEFAULT), Charsets.UTF_8)
                            }.getOrNull()?.takeIf(String::isNotBlank)
                        } else {
                            null
                        }
                        val timestampMs = parts.getOrNull(4)?.toLongOrNull()?.coerceAtLeast(0L) ?: 0L
                        if (text.isNotBlank()) {
                            if (parts.getOrNull(3) == "1") {
                                onSensitiveCopied(text, timestampMs)
                            } else {
                                onClipboardChanged(text, html, timestampMs)
                            }
                        }
                    }
                }
            }
            if (socket === local) {
                input = null
                helper = null
                pickupSocket = null
                app.nectarlink.android.mirror.ViewerTouches.helperGone()
                shizukuActive = false
                rootActive = false
                clipReads.values.forEach { it.complete(ClipboardRead.Unavailable) }
                runCatching { local.close() }
                helperEnded()
                if (_state.value == State.Running) _state.value = idleState()
                notifyChange()
                scheduleRetry()
            }
        }.start()
        notifyChange()
    }

    private var compileJob: Job? = null

    /**
     * A sideloaded app starts slowly after each install or update, about twice
     * as slowly, until Android compiles it during idle maintenance, often days
     * later. With the helper running, ask for that compile now, once per version.
     */
    private fun compileIfUpdated() {
        val version = app.nectarlink.android.BuildConfig.VERSION_CODE
        if (app.nectarlink.android.BuildConfig.DEBUG || compileJob?.isActive == true) return
        if (prefs().getInt(COMPILED_VERSION, -1) == version) return
        compileJob = scope.launch {
            delay(COMPILE_AFTER_MS)
            // Noted only once it's done: a helper that went away meanwhile is asked again at its next start.
            if (ackedWrite(COMPILE_MS) { "CW $it $COMPILE_APP_COMMAND" }) prefs().edit { putInt(COMPILED_VERSION, version) }
        }
    }

    /** Runs a shell command to its end, or for [COMMAND_MS]: then it fails and the command is left behind. */
    private fun run(adb: Connection, command: String) {
        val opened = java.util.concurrent.atomic.AtomicReference<AdbStream?>()
        within(COMMAND_MS, giveUp = { opened.get()?.close() }) {
            adb.openStream("shell:$command").use { stream ->
                opened.set(stream)
                val input = stream.openInputStream()
                val buffer = ByteArray(4096)
                // The library reports the end of a command's output as "Stream closed".
                try {
                    while (input.read(buffer) >= 0) Unit
                } catch (_: java.io.IOException) {
                }
            }
        }
    }

    /**
     * Starts through a PC this phone is plugged into with USB debugging allowed
     * (`docs/protocol/elevated-usb.md`), when Elevated isn't running. Called when
     * a PC connects, so plugging in is enough. After a helper that ended soon after
     * it started, it waits as long as a retry would ([HelperRestarts.holdOffLeft]),
     * so a link that keeps coming back doesn't start one each time (#1272).
     */
    suspend fun startOverUsb(): Boolean = withContext(Dispatchers.IO) {
        if (romServiceHasAllCapabilities() || held || input != null || BankingPause.isPaused(context)) {
            return@withContext running
        }
        if (!consented()) return@withContext false
        val wait = restarts.holdOffLeft(now())
        if (wait > 0) {
            usbStartJob?.cancel()
            usbStartJob = scope.launch {
                delay(wait)
                usbStartJob = null
                startOverUsb()
            }
            return@withContext false
        }
        lock.withLock { input != null || startOverUsbLocked() }
    }

    /**
     * The user tapped Set up: a PC on a cable may start Elevated again after it was
     * turned off, and does so now when it's plugged in already.
     */
    suspend fun setUpOverUsb(): Boolean = withContext(Dispatchers.IO) {
        if (!consented()) return@withContext false
        setHeld(false)
        startOverUsb()
    }

    /**
     * Whether Elevated may start: always outside Play; in the Play build only once the
     * user accepted its disclosure. Checked by [start], by [startOverUsbLocked]
     * itself, which every start over USB goes through (a PC on USB would otherwise
     * start it on a fresh install), by [setUpWithRoot], [setUpWithShizuku] and
     * [pair], and before [init] waits to start one set up by an earlier build;
     * pinned by `ElevatedConsentTest`.
     */
    private fun consented(): Boolean = ElevatedConsent.mayStart(
        play = BuildConfig.PLAY,
        accepted = app.nectarlink.android.ui.Disclosures.accepted(context, app.nectarlink.android.ui.Disclosures.Kind.Elevated),
    )

    /**
     * Asks the PC this phone is plugged into to run the grants and start the
     * helper over USB, then connects to it. The helper runs until the cable
     * comes out (its socket then closes, see [connectSocketLocked]); Wi-Fi coming
     * or going doesn't end it.
     */
    private suspend fun startOverUsbLocked(): Boolean {
        if (!consented()) return false
        val app = context.applicationContext as? app.nectarlink.android.NectarlinkApplication ?: return false
        // The PC refuses the whole request over a grant it doesn't know, and a grant for a
        // second user is one: that one waits for a start on the phone itself.
        val asked = grants().filterNot { "--user" in it }
        val (port, token) = app.core.elevatedUsbStart(context.applicationInfo.sourceDir, ::newToken, asked) ?: return false
        return runCatching {
            dropKeptHelperLocked()
            connectSocketLocked(port, token, overUsb = true)
            Log.i(TAG, "started over USB")
            // Set up with a cable instead of a pairing code: nothing left to type.
            PairingNotification.dismiss(context)
            cancelRetry()
            true
        }.getOrElse {
            Log.w(TAG, "the helper started over USB didn't answer", it)
            false
        }
    }

    /** Stops the helper and disconnects, and keeps it stopped until [start]. */
    suspend fun stop() = withContext(Dispatchers.IO) {
        keepStopped()
        lock.withLock { stopLocked() }
    }

    /**
     * [stop] without waiting for a start that's under way: nothing starts any more, and the helper
     * stops once that start is over. Not if something called [start] since: that one keeps it.
     */
    fun stopSoon(): Job {
        keepStopped()
        return scope.stopOnceFree(lock, wanted = { held }) { stopLocked() }
    }

    private fun keepStopped() {
        setHeld(true)
        cancelRetry()
        usbStartJob?.cancel()
        usbStartJob = null
        restarts.reset()
        usbEndedAt = null
    }

    /** Stops the helper while paused for a banking app; [onNetworkChanged] starts it again when resumed. */
    fun pauseForBanking() {
        if (romServiceActive && input == null) return
        cancelRetry()
        scope.launch(Dispatchers.IO) {
            lock.withLock { stopLocked() }
        }
    }

    private fun stopLocked() {
        val wasScreenOff = screenOffRequested
        screenOffRequested = false
        serviceClient?.let { client ->
            if (wasScreenOff && client.isConnected) {
                runCatching { client.setScreenOff(false) }
            }
            client.disconnect()
            serviceStatus = null
        }
        val writer = input
        input = null
        helper = null
        app.nectarlink.android.mirror.ViewerTouches.helperGone()
        callAudioSupported = false
        // A helper that stays when its connection closes (#1246) is told to stop. One that hangs
        // may not take even that: its connection closes all the same, and never holds this up.
        val told = writer != null && runCatching {
            within(STOP_MS) { (!wasScreenOff || sendNow(writer, "P 1", STOP_MS)) && sendNow(writer, InputServer.QUIT, STOP_MS) }
        }.getOrDefault(false)
        runCatching { socket?.close() }
        socket = null
        if (wasScreenOff) {
            // Let InputServer restore panel power and brightness before its process is torn down.
            runCatching { Thread.sleep(150) }
        }
        rootActive = false
        val wasShizuku = shizukuActive
        shizukuActive = false
        if (told) {
            keepHelper(null)
            if (wasShizuku) ShizukuElevated.stop(context)
        } else {
            dropKeptHelperLocked()
        }
        runCatching { shell?.close() }
        runCatching {
            rootProcess?.let { proc ->
                if (!proc.waitFor(200, java.util.concurrent.TimeUnit.MILLISECONDS)) {
                    proc.destroyForcibly()
                }
            }
        }
        runCatching { adb?.disconnect() }
        shell = null
        rootProcess = null
        // Stopped here, not ended by itself: no wait for the next start.
        restarts.stopped()
        usbHelper = false
        _state.value = idleState()
        notifyChange()
    }

    /**
     * Forgets the pairing (the user turned Elevated off), after giving back what Elevated
     * granted while its helper still runs ([giveBack]). With no helper running nothing can
     * run it, and none starts while Elevated is off, except, outside Play, one a PC on USB
     * starts, which grants it all again as it starts. What Elevated noted it gave stays
     * noted until it's given back.
     */
    suspend fun forget() {
        app.nectarlink.android.ui.Disclosures.forgetElevated(context)
        cancelRetry()
        val gaveBack = giveBack()
        stop()
        // Without the helper NectarLink still has the permission to do this one itself.
        if (!gaveBack && GiveBack.Shared.UsbDebugging.key in prefs().getStringSet(GAVE, null).orEmpty()) {
            setUsbDebugging(false)
        }
        prefs().edit {
            putBoolean(PAIRED, false)
            putBoolean(ROOT, false)
            putBoolean(SHIZUKU, false)
            if (gaveBack) remove(GAVE)
        }
        runCatching { adb?.close() }
        adb = null
        AdbKey.delete(context.noBackupFilesDir.resolve("adb"))
        _state.value = State.NotSetUp
        notifyChange()
    }

    /** Told when Elevated starts or stops (what the phone offers changes). */
    @Volatile var onChange: () -> Unit = {}

    private val _changes = MutableSharedFlow<Unit>(
        extraBufferCapacity = 1,
        onBufferOverflow = BufferOverflow.DROP_OLDEST,
    )
    /** Emits whenever Elevated starts, stops, or provisions permissions. */
    val changes: SharedFlow<Unit> = _changes.asSharedFlow()

    private fun notifyChange() {
        onChange()
        _changes.tryEmit(Unit)
    }

    /** Told when the shell helper observes a primary clipboard change in the background: `(text, html, timestampMs)`. */
    @Volatile var onClipboardChanged: (String, String?, Long) -> Unit = { _, _, _ -> }
    @Volatile var onSensitiveCopied: (String, Long) -> Unit = { _, _ -> }
    /** Told when the shell helper observes a copied image in the background (#1499). */
    @Volatile var onClipboardImageChanged: (ClipboardImageEvent) -> Unit = {}

    /** The phone refuses the helper's taps and keys (Xiaomi, until USB debugging (Security settings) is on). */
    @Volatile var onInputBlocked: () -> Unit = {}

    /** Told when the phone was picked up while its screen was dark for a PC, and the helper lit it (#1424). */
    @Volatile var onScreenLitHere: () -> Unit = {}

    /** The helper's connection that said picking the phone up lights its screen ([InputServer.PICKUP]). */
    @Volatile private var pickupSocket: java.net.Socket? = null

    /**
     * Whether touching the phone lights its screen while it's dark for a PC
     * (#1424): the shell helper runs, connected, and can read the phone's
     * touchscreen. Not through the system service, which doesn't watch for
     * it, nor in the Play build ([HelperOffers.screenPickup]).
     */
    val watchesPickup: Boolean
        get() = HelperOffers.screenPickup(
            play = BuildConfig.PLAY,
            connected = input != null,
            helperSaid = pickupSocket.let { it != null && it === socket },
            serviceDarkens = activeService(NectarlinkServiceContract.CAP_DISPLAY_POWER) != null,
        )

    /** Whether it did, since the helper started. */
    private val inputRefusal = InputRefusal()

    /**
     * Whether the PC's input should go to the helper: not once the phone refused it
     * while Assist is on to take it instead (#1288).
     */
    fun takesInput(assistRunning: Boolean): Boolean = inputRefusal.toHelper(assistRunning)

    /** Whether a refusal should be reported to the PC for this mirroring (#1288, #1509). */
    fun shouldNotifyInputBlocked(assistRunning: Boolean, appWindow: Boolean): Boolean =
        inputRefusal.shouldNotifyPc(assistRunning, appWindow)

    /** Notes that an app window was told the helper's input is refused; false if already told. */
    fun markAppWindowInputBlockedNotified(pcId: String, session: UInt): Boolean =
        inputRefusal.markAppWindowNotified(pcId, session)

    /** True once per app window when input arrives after the helper was already refused (#1509). */
    fun shouldNotifyBlockedAppWindow(pcId: String, session: UInt): Boolean =
        inputRefusal.notifyBlockedAppWindow(pcId, session)

    /** Drops refusal-notice tracking for a closed app window. */
    fun forgetBlockedWindow(pcId: String, session: UInt) = inputRefusal.forgetWindow(pcId, session)

    // ---- Input ----

    /**
     * The PC's input as real events; false if Elevated isn't running. From a phone or tablet that
     * sees this screen ([viewer]) the helper looks at what's in front first ([InputServer.VIEWER]).
     */
    fun handle(event: MirrorInputEvent, viewer: Boolean = false): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_INPUT_INJECTION)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) {
                val (w, h) = screen()
                return handleOnWithService(client, null, w, h, event)
            }
            return offMain.post(HelperInput("service", event) {
                val (w, h) = screen()
                handleOnWithService(client, null, w, h, it)
            })
        }
        if (input == null) return false
        if (Thread.currentThread() === offMain.sender) {
            val (w, h) = screen()
            return handleOn(null, w, h, event, screenFinger(), viewer)
        }
        return offMain.post(HelperInput(if (viewer) "viewer" else "screen", event) {
            val (w, h) = screen()
            handleOn(null, w, h, it, screenFinger(), viewer)
        })
    }

    /** The density the wheel's finger moves by on the phone's screen; null with that off. */
    private fun screenFinger(): Float? = if (WheelAsFinger.isOn(context)) density() else null

    /**
     * The PC's input on display [display] (an app window's, [w] × [h]
     * pixels), or the screen when null. With [finger], the display's density,
     * the wheel scrolls as a finger does ([WheelFinger]), except over a
     * slider ([WheelOverSlider]); not through the system service, which
     * can't take a finger away without lifting it.
     */
    fun handleOn(
        display: Int?,
        w: Float,
        h: Float,
        event: MirrorInputEvent,
        finger: Float? = null,
        viewer: Boolean = false,
    ): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_INPUT_INJECTION)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) {
                return handleOnWithService(client, display, w, h, event)
            }
            return offMain.post(HelperInput("service $display", event) { handleOnWithService(client, display, w, h, it) })
        }
        val writer = input ?: return false
        val to = if (viewer) "${InputServer.VIEWER} " else display?.let { "@$it " }.orEmpty()
        val line = to + when (event) {
            is MirrorInputEvent.Touch -> {
                val action = when (event.action) {
                    TouchPhase.DOWN -> "D"
                    TouchPhase.MOVE -> "M"
                    TouchPhase.UP -> "U"
                }
                // Another finger held with the first (#739): `MT`, as `P` is the screen's power.
                val finger = event.pointer.toInt()
                if (finger == 0) "$action ${event.x * w} ${event.y * h}" else "MT $finger $action ${event.x * w} ${event.y * h}"
            }
            is MirrorInputEvent.Scroll -> if (event.page) {
                PageSwipe.line(event.x * w, event.y * h, w, h, density(), down = event.dy > 0)
            } else if (finger != null && !WheelOverSlider.atPointer(display, event.x * w, event.y * h, finger)) {
                WheelFinger.line(WheelFinger.Turn(event.x * w, event.y * h, event.dx, event.dy, w, h, finger))
            } else {
                "S ${event.x * w} ${event.y * h} ${event.dx} ${event.dy}"
            }
            is MirrorInputEvent.Key -> keys[event.key]?.let { "K $it" } ?: when {
                // No key code selects all: Ctrl+A, which text fields take as a shortcut.
                event.key == "select_all" -> "Y ${KeyEvent.KEYCODE_A} ${KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON}"
                event.key == "notifications" && display == null -> "C cmd statusbar expand-notifications"
                else -> return true
            }
            // A key typed on the PC types; anything longer (a paste, a word from
            // an input method, an emoji) goes on the clipboard, quietly, and is
            // pasted at once: typing it out took a moment per letter, and a line
            // break typed as Enter sends a chat message early.
            is MirrorInputEvent.Text -> return when {
                event.text.isEmpty() -> true
                event.text == "\n" || event.text == "\r" || event.text == "\r\n" ->
                    send(writer, "${to}K ${KeyEvent.KEYCODE_ENTER}")
                event.text.length == 1 && event.text[0].code in 32..126 -> send(writer, "${to}T ${event.text}")
                // Through the clipboard of the display the text is for: an app window's
                // display is on a virtual device with a clipboard of its own (#713).
                // In order with the paste, without waiting: input doesn't hold up.
                else -> {
                    val clip = clipLine(event.text, null, false) ?: return false
                    send(writer, "${to}B $clip") && send(writer, "${to}K ${KeyEvent.KEYCODE_PASTE}")
                }
            }
            is MirrorInputEvent.Mouse -> MouseEvents.line(
                MouseEvents.Line(event.x * w, event.y * h, event.buttons.toInt(), event.dx, event.dy, event.away),
            )
            is MirrorInputEvent.Gamepad ->
                "G ${event.buttons} ${event.lx} ${event.ly} ${event.rx} ${event.ry} ${event.lt} ${event.rt}"
        }
        return send(writer, line)
    }

    /**
     * Types single-line printable ASCII [text] on app-window [display] as key
     * events (`T`), avoiding the clipboard (which Android blocks while locked, #1586).
     */
    internal fun typeTextOn(display: Int, text: String): Boolean {
        if (text.isEmpty()) return true
        val client = activeService(NectarlinkServiceContract.CAP_INPUT_INJECTION)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) {
                return client.injectText(display, text)
            }
            offMain.execute { client.injectText(display, text) }
            return true
        }
        val writer = input ?: return false
        return send(writer, "@$display T $text")
    }

    /** A page through the system service, step by step on the sending thread, as the helper does it ([PageSwipe]). */
    private fun swipePage(
        client: NectarlinkServiceClient,
        display: Int,
        event: MirrorInputEvent.Scroll,
        w: Float,
        h: Float,
    ): Boolean {
        val page = PageSwipe.of(event.x * w, event.y * h, w, h, density(), down = event.dy > 0) ?: return true
        var took = true
        page.play(now = android.os.SystemClock::uptimeMillis, sleep = Thread::sleep) { action, x, y ->
            val step = when (action) {
                MultiTouch.DOWN -> NectarlinkServiceContract.TOUCH_DOWN
                MultiTouch.MOVE -> NectarlinkServiceContract.TOUCH_MOVE
                else -> NectarlinkServiceContract.TOUCH_UP
            }
            took = client.injectTouch(display, step, x, y) && took
        }
        return took
    }

    private fun handleOnWithService(
        client: NectarlinkServiceClient,
        display: Int?,
        w: Float,
        h: Float,
        event: MirrorInputEvent,
    ): Boolean {
        val targetDisplay = display ?: -1
        return when (event) {
            is MirrorInputEvent.Touch -> {
                // The system service holds one finger; this phone doesn't offer more (#739).
                if (event.pointer.toInt() != 0) return true
                val action = when (event.action) {
                    TouchPhase.DOWN -> NectarlinkServiceContract.TOUCH_DOWN
                    TouchPhase.MOVE -> NectarlinkServiceContract.TOUCH_MOVE
                    TouchPhase.UP -> NectarlinkServiceContract.TOUCH_UP
                }
                client.injectTouch(targetDisplay, action, event.x * w, event.y * h)
            }
            is MirrorInputEvent.Scroll -> if (event.page) {
                swipePage(client, targetDisplay, event, w, h)
            } else {
                client.injectScroll(targetDisplay, event.x * w, event.y * h, event.dx, event.dy)
            }
            is MirrorInputEvent.Key -> keys[event.key]?.let {
                client.injectKey(targetDisplay, it, 0)
            } ?: when {
                event.key == "select_all" ->
                    client.injectKey(targetDisplay, KeyEvent.KEYCODE_A, KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON)
                event.key == "notifications" && display == null ->
                    client.expandNotifications()
                else -> true
            }
            is MirrorInputEvent.Text -> when {
                event.text.isEmpty() -> true
                event.text == "\n" || event.text == "\r" || event.text == "\r\n" ->
                    client.injectKey(targetDisplay, KeyEvent.KEYCODE_ENTER, 0)
                event.text.length == 1 && event.text[0].code in 32..126 ->
                    client.injectText(targetDisplay, event.text)
                else ->
                    client.setClipboard(event.text, null, false) &&
                        client.injectKey(targetDisplay, KeyEvent.KEYCODE_PASTE, 0)
            }
            // The system service has no mouse to inject, and this phone doesn't offer one then.
            is MirrorInputEvent.Mouse -> true
            is MirrorInputEvent.Gamepad ->
                client.injectGamepad(
                    targetDisplay,
                    event.buttons.toInt(),
                    event.lx.toInt(),
                    event.ly.toInt(),
                    event.rx.toInt(),
                    event.ry.toInt(),
                    event.lt.toInt(),
                    event.rt.toInt(),
                )
        }
    }

    /** Moves the music volume to this index through the helper, false if it isn't running. */
    fun setMusicVolume(index: Int): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) return client.setMusicVolume(index)
            offMain.execute { client.setMusicVolume(index) }
            return true
        }
        val writer = input ?: return false
        return send(writer, "V $index")
    }

    // ---- The PC's mouse on the phone (#107) ----

    /** What the helper answered to pointer questions (`FI` and `FP` kept apart so a late `FP` can't spoil `FS`). */
    private val pointerStartReplies = java.util.concurrent.LinkedBlockingQueue<String>()
    private val pointerWhereReplies = java.util.concurrent.LinkedBlockingQueue<String>()

    /**
     * Counts who has the pointer: a new one each time it's shown, taken away, or
     * goes with its helper. Whoever showed it still has it while this is the same.
     */
    val pointerTurn: Long get() = _pointerTurn.get()
    private val _pointerTurn = java.util.concurrent.atomic.AtomicLong()

    /** The screen and pointer scale for the PC's mouse here. */
    data class PointerInfo(val width: Int, val height: Int, val scale: Float)

    /**
     * Starts the PC's mouse here: the pointer shows at the [edge] ([FacingEdge])
     * it came in from, [y] (0 to 1) of the way along it. Null without Elevated or
     * when it couldn't start. Can take a second the first time; not on the main thread.
     */
    fun pointerStart(edge: String, y: Float): PointerInfo? {
        _pointerTurn.incrementAndGet()
        val client = activeService(NectarlinkServiceContract.CAP_POINTER_FLOW)
        if (client != null) {
            val info = client.pointerStart(edge, y) ?: return null
            return PointerInfo(info.width, info.height, info.scale).takeIf { it.width > 0 && it.height > 0 && it.scale > 0f }
        }
        val writer = input ?: return null
        pointerStartReplies.clear()
        if (!sendInOrder(writer, "FS $edge $y", POINTER_START_MS)) return null
        val reply = pointerStartReplies.poll(POINTER_START_MS, java.util.concurrent.TimeUnit.MILLISECONDS) ?: return null
        val (w, h, scale) = reply.removePrefix("FI ").split(' ').takeIf { it.size == 3 } ?: return null
        val info = PointerInfo(w.toIntOrNull() ?: 0, h.toIntOrNull() ?: 0, scale.toFloatOrNull() ?: 0f)
        return info.takeIf { it.width > 0 && it.height > 0 && it.scale > 0f }
    }

    /** Moves the PC's mouse here by counts, with [buttons] held (bits: left, right, middle). */
    fun pointerMove(dx: Int, dy: Int, buttons: Int, wheel: Int): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_POINTER_FLOW)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) return client.pointerMove(dx, dy, buttons, wheel)
            offMain.execute { client.pointerMove(dx, dy, buttons, wheel) }
            return true
        }
        val writer = input ?: return false
        return send(writer, "FM $dx $dy $buttons $wheel")
    }

    /** Where the pointer is, in pixels; null when unknown. Not on the main thread. */
    fun pointerWhere(): Pair<Float, Float>? {
        val client = activeService(NectarlinkServiceContract.CAP_POINTER_FLOW)
        if (client != null) {
            return client.pointerWhere()
        }
        val writer = input ?: return null
        pointerWhereReplies.clear()
        if (!sendNow(writer, "FW", POINTER_WHERE_MS)) return null
        val reply = pointerWhereReplies.poll(POINTER_WHERE_MS, java.util.concurrent.TimeUnit.MILLISECONDS) ?: return null
        val (x, y) = reply.removePrefix("FP ").split(' ').takeIf { it.size == 2 } ?: return null
        val at = (x.toFloatOrNull() ?: -1f) to (y.toFloatOrNull() ?: -1f)
        return at.takeIf { it.first >= 0f && it.second >= 0f }
    }

    /** Presses [code] with [meta] held, on the phone's own screen (#651). */
    fun keyCode(code: Int, meta: Int): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_INPUT_INJECTION)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) return client.injectKey(-1, code, meta)
            offMain.execute { client.injectKey(-1, code, meta) }
            return true
        }
        val writer = input ?: return false
        return send(writer, if (meta == 0) "K $code" else "Y $code $meta")
    }

    /** The PC's mouse went back to the PC. */
    fun pointerStop() {
        _pointerTurn.incrementAndGet()
        val client = activeService(NectarlinkServiceContract.CAP_POINTER_FLOW)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) {
                client.pointerStop()
            } else {
                offMain.execute { client.pointerStop() }
            }
            return
        }
        val writer = input ?: return
        send(writer, "FX")
    }

    /** Sends a gamepad state directly through the Elevated helper. */
    fun sendGamepad(buttons: Int, lx: Int, ly: Int, rx: Int, ry: Int, lt: Int, rt: Int): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_INPUT_INJECTION)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) {
                return client.injectGamepad(-1, buttons, lx, ly, rx, ry, lt, rt)
            }
            offMain.execute { client.injectGamepad(-1, buttons, lx, ly, rx, ry, lt, rt) }
            return true
        }
        val writer = input ?: return false
        return send(writer, "G $buttons $lx $ly $rx $ry $lt $rt")
    }

    /**
     * Opens a 48 kHz 16-bit stereo PCM audio stream from the Elevated helper
     * (`InputServer` command `"A"`) or the system service. Returns null if Elevated isn't running.
     */
    fun openAudioStream(): ElevatedAudioStream? {
        val client = activeService(NectarlinkServiceContract.CAP_DEVICE_AUDIO)
        if (client != null) {
            return client.openDeviceAudio()?.let(::PfdAudioStream)
        }
        val (port, token) = helper ?: return null
        return runCatching {
            // The helper proves it's the one this app started before the token goes out.
            SocketAudioStream(HelperProof.open(port, token, "A", PROOF_MS))
        }.onFailure { Log.w(TAG, "can't open Elevated audio stream", it) }.getOrNull()
    }

    /**
     * Opens the call in progress's sound from the Elevated helper ([CallAudio]) or the system service:
     * the other party arrives on the stream, what's written goes into the
     * call. Null, with the helper's reason logged, if it can't.
     */
    fun openCallAudio(): ElevatedCallAudioStream? {
        callAudioEnded.set(null)
        val client = activeService(NectarlinkServiceContract.CAP_CALL_AUDIO)
        if (client != null) {
            val pfd = client.openCallAudio() ?: return null
            val stream = PfdCallAudioStream(pfd)
            val answer = SystemServiceBridge.readCallAudioAnswer(stream.inputStream, CALL_AUDIO_ANSWER_MS.toLong()) {
                runCatching { stream.close() }
            }
            if (answer != "OK") {
                Log.w(TAG, "no call sound from system service: ${answer ?: "timeout"}")
                runCatching { stream.close() }
                return null
            }
            return stream
        }
        return askCallAudio("CALL")?.let(::SocketCallAudioStream)
    }

    /** Whether the helper that carries an app's voice chat is there to ask. */
    val appCallAudioAvailable: Boolean get() = helper != null

    /** The uids of the apps in a voice chat now ([VoiceChats]), or null if the helper can't say. Blocks briefly. */
    fun voiceChatUids(): List<Int>? {
        val (port, token) = helper ?: return null
        return runCatching {
            HelperProof.open(port, token, "VOICECHATS", PROOF_MS).use { socket ->
                socket.soTimeout = CALL_AUDIO_ANSWER_MS
                val answer = socket.getInputStream().bufferedReader().readLine().orEmpty()
                if (answer != "OK" && !answer.startsWith("OK ")) return null
                answer.removePrefix("OK").split(' ').mapNotNull { it.toIntOrNull() }
            }
        }.onFailure { Log.w(TAG, "can't ask the Elevated helper about voice chats", it) }.getOrNull()
    }

    /** Opens an app's voice chat ([AppCallAudio]) for the app running as [uid], through the helper. */
    fun openAppCallAudio(uid: Int): ElevatedCallAudioStream? {
        callAudioEnded.set(null)
        return askCallAudio("CALLAPP $uid")?.let(::SocketCallAudioStream)
    }

    /**
     * Whether this phone lets the helper reach a call's sound (Android 13+ and
     * the audio HAL's telephony Rx/Tx devices): checked each time the helper
     * starts, and `call.audio` is offered only when true.
     */
    @Volatile var callAudioSupported: Boolean = false
        private set

    /** Why the helper last ended a call's sound by itself ([CallAudio.ENDED]), until the next opens. */
    private val callAudioEnded = java.util.concurrent.atomic.AtomicReference<String?>()

    /**
     * Why the helper ended the call's sound it carried by itself, once: null when
     * it didn't say (the connection closed, or the system service carried it).
     */
    fun takeCallAudioEnded(): String? = callAudioEnded.getAndSet(null)

    private fun checkCallAudio() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        Thread {
            val supported = askCallAudio("CALLCHECK")?.also { runCatching { it.close() } } != null
            if (supported != callAudioSupported && helper != null) {
                callAudioSupported = supported
                Log.i(TAG, "call sound on a PC: ${if (supported) "supported" else "not supported"}")
                notifyChange()
            }
        }.start()
    }

    /** Sends a call-sound command to the helper: the socket after its `OK`, or null. */
    private fun askCallAudio(command: String): java.net.Socket? {
        val (port, token) = helper ?: return null
        val socket = runCatching {
            HelperProof.open(port, token, command, PROOF_MS).apply { soTimeout = CALL_AUDIO_ANSWER_MS }
        }.onFailure { Log.w(TAG, "can't reach the Elevated helper for call sound", it) }.getOrNull() ?: return null
        // The answer line, read byte by byte so no sound after it is swallowed.
        val answer = runCatching {
            val line = StringBuilder()
            while (true) {
                val b = socket.getInputStream().read()
                if (b < 0 || b == '\n'.code || line.length > CallAudio.MAX_LINE_CHARS) break
                line.append(b.toChar())
            }
            line.toString()
        }.getOrDefault("")
        if (answer != "OK") {
            Log.w(TAG, "no call sound: $answer")
            runCatching { socket.close() }
            return null
        }
        socket.soTimeout = 0
        return socket
    }

    /** Lets NectarLink see which app is in front (for Pause for banking apps); false if Elevated isn't running. */
    fun grantUsageAccess(): Boolean {
        if (!BuildConfig.BANKING_PAUSE) return false
        val client = activeService()
        if (client != null) {
            return client.provisionAppPermissions(context.packageName)
        }
        val had = BankingPause.hasUsageAccess(context)
        return runCommand("appops set ${context.packageName} GET_USAGE_STATS allow").also { sent ->
            if (sent && !had) noteGiven(listOf(GiveBack.Shared.UsageAccess))
        }
    }

    /**
     * Marks the received texts of a conversation read in the phone's messages,
     * through the helper (the shell may change them once allowed; see
     * [InputServer]). False when the helper isn't running.
     */
    fun markSmsRead(thread: Long): Boolean {
        // The Play build doesn't write the phone's messages as the shell: only the
        // messaging app's own "Mark as read" works there.
        if (thread <= 0 || BuildConfig.PLAY) return false
        val writer = input ?: return false
        return send(writer, "R $thread")
    }

    private val ackedWriteSeq = java.util.concurrent.atomic.AtomicLong()
    private val ackedWrites = java.util.concurrent.ConcurrentHashMap<Long, java.util.concurrent.CompletableFuture<Boolean>>()
    private val clipReads = java.util.concurrent.ConcurrentHashMap<Long, java.util.concurrent.CompletableFuture<ClipboardRead>>()

    /** Result of a one-shot clipboard read through the shell helper (#1315). */
    sealed interface ClipboardRead {
        data class Clip(
            val text: String,
            val html: String?,
            val sensitive: Boolean,
            val own: Boolean,
            val timestampMs: Long,
        ) : ClipboardRead

        data object Empty : ClipboardRead
        data object Unavailable : ClipboardRead
    }

    /** Event emitted by [InputServer] when a non-sensitive image is copied on the phone (#1499). */
    sealed interface ClipboardImageEvent {
        data class Ready(
            val seq: Long,
            val mime: String,
            val size: Long,
            val uri: String,
            val timestampMs: Long,
        ) : ClipboardImageEvent

        data class TooLarge(
            val uri: String,
            val timestampMs: Long,
        ) : ClipboardImageEvent
    }

    /** Parses a `CLIPIMG\t...` or `CLIPIMG_LARGE\t...` line from [InputServer], or null when malformed. */
    internal fun parseClipboardImageEvent(line: String): ClipboardImageEvent? {
        val parts = line.split('\t')
        val decoder = java.util.Base64.getDecoder()
        return when (parts.getOrNull(0)) {
            "CLIPIMG" -> {
                if (parts.size < 6) return null
                val seq = parts[1].toLongOrNull()?.takeIf { it > 0L } ?: return null
                val mime = parts[2].trim().lowercase().takeIf { it.startsWith("image/") } ?: return null
                val size = parts[3].toLongOrNull()?.takeIf { it in 1L..HelperClipboard.MAX_AUTO_CLIP_IMAGE_BYTES } ?: return null
                val uri = runCatching { String(decoder.decode(parts[4]), Charsets.UTF_8) }
                    .getOrNull()?.takeIf(String::isNotBlank) ?: return null
                val timestampMs = parts[5].toLongOrNull()?.coerceAtLeast(0L) ?: 0L
                ClipboardImageEvent.Ready(seq, mime, size, uri, timestampMs)
            }
            "CLIPIMG_LARGE" -> {
                if (parts.size < 3) return null
                val uri = runCatching { String(decoder.decode(parts[1]), Charsets.UTF_8) }
                    .getOrNull()?.takeIf(String::isNotBlank) ?: return null
                val timestampMs = parts[2].toLongOrNull()?.coerceAtLeast(0L) ?: 0L
                ClipboardImageEvent.TooLarge(uri, timestampMs)
            }
            else -> null
        }
    }

    /**
     * Fetches the raw bytes of a pending copied image announced via [ClipboardImageEvent.Ready]
     * over a dedicated loopback connection so large images never stall the control socket (#1499).
     * Returns null on the main thread, when unavailable, or if the image expired/exceeds [maxBytes].
     */
    fun fetchClipboardImage(
        seq: Long,
        maxBytes: Int = HelperClipboard.MAX_AUTO_CLIP_IMAGE_BYTES.toInt(),
    ): ByteArray? {
        if (seq <= 0L || maxBytes <= 0) return null
        if (Looper.myLooper() == Looper.getMainLooper()) return null
        val (port, token) = helper ?: return null
        return runCatching {
            HelperProof.open(port, token, "${HelperClipboard.CLIP_IMAGE_CMD} $seq", PROOF_MS).use { stream ->
                stream.soTimeout = CLIPBOARD_IMAGE_FETCH_MS
                val dataIn = java.io.DataInputStream(stream.inputStream)
                val len = dataIn.readInt()
                if (len <= 0 || len > maxBytes) return@use null
                ByteArray(len).also { dataIn.readFully(it) }
            }
        }.onFailure { Log.d(TAG, "can't fetch copied image from helper: ${it.javaClass.name}") }.getOrNull()
    }

    /** Parses a `CR\t<seq>\t...` reply from [InputServer], or null when malformed. */
    internal fun parseClipboardReadReply(line: String): Pair<Long, ClipboardRead>? {
        val parts = line.split('\t')
        if (parts.size < 3 || parts[0] != "CR") return null
        val seq = parts[1].toLongOrNull() ?: return null
        return when (parts[2]) {
            "empty" -> seq to ClipboardRead.Empty
            "clip" -> {
                if (parts.size < 8) return null
                val decoder = java.util.Base64.getDecoder()
                val text = runCatching {
                    String(decoder.decode(parts[3]), Charsets.UTF_8)
                }.getOrNull() ?: return null
                if (text.isBlank()) return seq to ClipboardRead.Empty
                val html = parts[4].takeIf(String::isNotEmpty)?.let { b64 ->
                    runCatching { String(decoder.decode(b64), Charsets.UTF_8) }
                        .getOrNull()
                        ?.takeIf(String::isNotBlank)
                }
                val sensitive = parts[5] == "1"
                val own = parts[6] == "1"
                val timestampMs = parts[7].toLongOrNull()?.coerceAtLeast(0L) ?: 0L
                seq to ClipboardRead.Clip(text, html, sensitive, own, timestampMs)
            }
            else -> null
        }
    }

    /**
     * Sends [line] (with the number of this change first) to the helper and waits up to
     * [waitMs] for it to say how the change went (`SW <seq> ok|fail`). False when the helper
     * isn't running, says it didn't change, or doesn't answer. Not on the main thread.
     */
    private fun ackedWrite(waitMs: Long, line: (Long) -> String): Boolean {
        val writer = input ?: return false
        return ackedWriteTo(writer, waitMs, line)
    }

    /** [ackedWrite] to the helper on [writer]. */
    private fun ackedWriteTo(writer: Writer, waitMs: Long, line: (Long) -> String): Boolean {
        val seq = ackedWriteSeq.incrementAndGet()
        val done = java.util.concurrent.CompletableFuture<Boolean>()
        ackedWrites[seq] = done
        try {
            if (!sendNow(writer, line(seq), waitMs)) return false
            return runCatching { done.get(waitMs, java.util.concurrent.TimeUnit.MILLISECONDS) }.getOrDefault(false)
        } finally {
            ackedWrites.remove(seq)
        }
    }

    /** When the helper last answered anything (`SW`, uptime), or null before it has. */
    @Volatile private var helperHeard: Long? = null
    private val checkingHelper = java.util.concurrent.atomic.AtomicBoolean(false)

    /**
     * Asks the running helper whether it still answers, unless it did a
     * moment ago, and when it doesn't, closes its connection: Elevated then
     * stops and starts again as when the helper stops (#528, [HelperLiveness]).
     * Takes up to a few seconds. Nothing to do through the system service,
     * whose connection says itself when it ends.
     */
    suspend fun checkHelper() = withContext(Dispatchers.IO) {
        val local = socket ?: return@withContext
        val writer = input ?: return@withContext
        val now = android.os.SystemClock.uptimeMillis()
        if (!HelperLiveness.due(now, helperHeard, awaiting = ackedWrites.isNotEmpty() || clipReads.isNotEmpty())) return@withContext
        if (!checkingHelper.compareAndSet(false, true)) return@withContext
        try {
            var missed = 0
            while (socket === local) {
                val answered = runCatching {
                    // Twice: once for its turn to write, once for the answer. The write itself may hang too.
                    within(HelperLiveness.ANSWER_MS * 2 + 500) { ackedWriteTo(writer, HelperLiveness.ANSWER_MS) { "PING $it" } }
                }.getOrDefault(false)
                when (HelperLiveness.afterPing(answered, missed)) {
                    HelperLiveness.Next.ALIVE -> break
                    HelperLiveness.Next.ASK_AGAIN -> missed++
                    HelperLiveness.Next.GONE -> {
                        Log.w(TAG, "the helper stopped answering: starting it again")
                        // A new one, not this one again.
                        retireKeptHelper()
                        // Its reader ends on this, and does what ends the helper.
                        if (socket === local) runCatching { local.close() }
                        break
                    }
                }
            }
        } finally {
            checkingHelper.set(false)
        }
    }

    /** A change to the phone's messages, through [ackedWrite]. */
    private fun smsWrite(line: (Long) -> String): Boolean = ackedWrite(SMS_WRITE_MS, line)

    /**
     * Marks one received message of the phone's messages unread through the helper (the shell may
     * change them once allowed; see [InputServer]). True only when it reads back unread.
     */
    fun markSmsUnread(mms: Boolean, id: Long): Boolean {
        // Not in the Play build, which doesn't write the phone's messages as the shell.
        if (id <= 0 || BuildConfig.PLAY) return false
        return smsWrite { "SU $it ${if (mms) "mms" else "sms"} $id" }
    }

    /**
     * Deletes a conversation of the phone's messages ([ids] empty) up to [before] (ms), which it
     * needs, or only those of its messages (`sms:12`, `mms:7`, with no [before]), through the
     * helper. True only when nothing of it reads back.
     */
    fun deleteSms(thread: Long, ids: List<Pair<Boolean, Long>>, before: Long?): Boolean {
        // Not in the Play build, which doesn't write the phone's messages as the shell.
        if (thread <= 0 || ids.any { it.second <= 0 } || BuildConfig.PLAY) return false
        // A whole conversation always has its date and named messages never do: nothing deletes unbounded.
        if (ids.isEmpty() == (before == null) || before != null && before <= 0) return false
        return smsWrite { seq ->
            if (before != null) {
                "SD $seq $thread @$before"
            } else {
                "SD $seq $thread ${ids.joinToString(",") { (mms, id) -> "${if (mms) "mms" else "sms"}:$id" }}"
            }
        }
    }

    /**
     * Has the shell helper turn NectarLink's notification access off and on again for
     * this Android user, as the user would in Android's settings (#1625): the one thing
     * that connects a listener Android holds as bound but never connected. The helper
     * does it only while access is on. False when the helper isn't running.
     */
    fun reconnectNotificationListener(): Boolean {
        val writer = input ?: return false
        val user = android.os.Process.myUid() / PER_USER_RANGE
        return send(writer, "C ${HelperAllowedCommands.listenerReconnectCommand(user)}")
    }

    /** Runs an allowed shell command through the Elevated helper or system service. */
    fun runCommand(command: String): Boolean {
        if (BuildConfig.SERVICES_ADDON) {
            val requiredCap = SystemServiceBridge.requiredCapability(command, context.packageName)
            val client = activeService(requiredCap)
            if (client != null && SystemServiceBridge.executeCommand(client, command, context.packageName)) {
                return true
            }
        }
        val writer = input ?: return false
        return send(writer, "C $command")
    }

    /** Has the helper empty the clipboard if `text` is still on it; false if it isn't running. */
    fun clearClipboard(text: String): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC)
        if (client != null) {
            return client.clearClipboard(text)
        }
        if (!mainUser) return false
        val writer = input ?: return false
        val b64 = android.util.Base64.encodeToString(text.toByteArray(Charsets.UTF_8), android.util.Base64.NO_WRAP)
        return send(writer, "X $b64")
    }

    /**
     * Reads the phone's current clipboard once through the shell helper (#1315).
     * Returns [ClipboardRead.Unavailable] when the helper isn't running, doesn't
     * answer within [CLIPBOARD_READ_MS], on the main thread, or outside the main user.
     */
    fun readClipboard(): ClipboardRead {
        if (!mainUser) return ClipboardRead.Unavailable
        val writer = input ?: return ClipboardRead.Unavailable
        if (Looper.myLooper() == Looper.getMainLooper()) return ClipboardRead.Unavailable
        val seq = ackedWriteSeq.incrementAndGet()
        val done = java.util.concurrent.CompletableFuture<ClipboardRead>()
        clipReads[seq] = done
        try {
            if (!sendNow(writer, "BR $seq", CLIPBOARD_READ_MS)) return ClipboardRead.Unavailable
            return runCatching { done.get(CLIPBOARD_READ_MS, java.util.concurrent.TimeUnit.MILLISECONDS) }
                .getOrDefault(ClipboardRead.Unavailable)
        } finally {
            clipReads.remove(seq)
        }
    }

    /**
     * Puts a PC's text on the clipboard through the helper, so the phone doesn't
     * pop up "copied" for a copy made on the PC: the phone's own clipboard, or with
     * [display] (an app window's) the one that display's apps paste from.
     *
     * For the phone's own clipboard, true only once the helper says the clip is on it: false
     * when it isn't running, says it didn't take, doesn't answer within [CLIPBOARD_WRITE_MS],
     * or on the main thread, which doesn't wait. The app writes it itself then (#1049).
     */
    fun setClipboard(text: String, html: String?, sensitive: Boolean = false, display: Int? = null): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC)
        if (client != null && display == null) {
            return client.setClipboard(text, html, sensitive)
        }
        val writer = input ?: return false
        val clip = clipLine(text, html, sensitive) ?: return false
        if (display != null) return send(writer, "@$display B $clip")
        if (!mainUser) return false
        if (Looper.myLooper() == Looper.getMainLooper()) return false
        return ackedWrite(CLIPBOARD_WRITE_MS) { seq -> "BW $seq $clip" }.also { took ->
            if (!took) Log.i(TAG, "the helper didn't put a clip on the clipboard; the app does")
        }
    }

    /**
     * What the helper's `B` takes: the text, the HTML (or nothing) and whether
     * it's sensitive. Without the HTML when both together are longer than a
     * line the helper takes, and null when the text alone is.
     */
    internal fun clipLine(text: String, html: String?, sensitive: Boolean): String? {
        val b64 = { value: String -> android.util.Base64.encodeToString(value.toByteArray(Charsets.UTF_8), android.util.Base64.NO_WRAP) }
        val room = InputServer.MAX_LINE_CHARS - CLIP_LINE_WORDS
        val plain = b64(text)
        if (plain.length > room) {
            Log.i(TAG, "a clip is too long for the helper")
            return null
        }
        val rich = html?.let(b64).orEmpty().takeIf { plain.length + it.length <= room }.orEmpty()
        return "$plain $rich ${if (sensitive) "1" else "0"}"
    }

    /**
     * Wakes the screen when it's off, as the power key would (the lock screen
     * shows if the phone is locked). Mirroring otherwise waits for someone to
     * turn the screen on by hand (#82).
     */
    fun wakeScreen(): Boolean {
        val client = activeService(NectarlinkServiceContract.CAP_DISPLAY_POWER)
        if (client != null) {
            val power = context.getSystemService(android.os.PowerManager::class.java)
            if (power?.isInteractive != false) return true
            return client.wakeScreen()
        }
        val writer = input ?: return false
        val power = context.getSystemService(android.os.PowerManager::class.java)
        if (power?.isInteractive != false) return true
        return send(writer, "K ${KeyEvent.KEYCODE_WAKEUP}")
    }

    /**
     * Has the helper watch the clipboard, or stop: it only needs to while some
     * device takes this phone's copies by itself. On some phones (a Xiaomi
     * with HyperOS) its watching left paste empty in every app (#655). Never
     * outside the main user, whose clipboard it would be.
     */
    fun setClipboardWatch(on: Boolean) {
        val wanted = on && mainUser
        if (clipboardWatchWanted == wanted) return
        clipboardWatchWanted = wanted
        val writer = input ?: return
        send(writer, "W ${if (wanted) 1 else 0}")
    }

    /** Turns the physical screen panel off or back on while mirroring. */
    fun setScreenOff(off: Boolean): Boolean {
        screenOffRequested = off
        val client = activeService(NectarlinkServiceContract.CAP_DISPLAY_POWER)
        if (client != null) {
            if (Thread.currentThread() === offMain.sender) return client.setScreenOff(off)
            offMain.execute { client.setScreenOff(off) }
            return true
        }
        val writer = input ?: return false.also { Log.i(TAG, "screen ${if (off) "off" else "on"} asked, Elevated isn't running") }
        return send(writer, "P ${if (off) 0 else 1}")
    }

    /**
     * True when the PC may hold several fingers down at once (#739): the
     * shell helper injects them as one gesture. The system service takes one
     * finger at a time, so not while it injects input.
     */
    val supportsMultiTouch: Boolean
        get() = input != null && activeService(NectarlinkServiceContract.CAP_INPUT_INJECTION) == null

    /**
     * True when the PC's mouse can be a mouse here (#1856): the shell helper injects it. Not on a
     * phone that refuses the helper's input, where Assist can play a finger's tap but no mouse.
     */
    val supportsMouse: Boolean
        get() = supportsMultiTouch && !inputRefusal.refused

    /**
     * Lifts the PC's fingers still down on [display] (null: the phone's own
     * screen), once that mirroring ends (#739): a key held on the PC when the
     * link dropped never sends its own lift.
     */
    fun liftFingers(display: Int?) {
        val writer = input ?: return
        send(writer, display?.let { "@$it MX" } ?: "MX")
    }

    /** The phone or tablet that saw this screen is gone: the helper stops looking for fingers here. */
    fun viewerGone() {
        val writer = input ?: return
        send(writer, InputServer.VIEWER_GONE)
    }

    /** True when the shell helper is running and can list/open owned secondary app profiles. */
    val supportsAppProfiles: Boolean get() = HelperOffers.appProfiles(helperConnected)

    /** Whether an app window can go on with what its app has open on the phone, and give it back. */
    val supportsAppContinue: Boolean get() = HelperOffers.appContinue(helperConnected, Build.VERSION.SDK_INT)

    /** Whether a PC can have this phone's desktop in a window. */
    fun supportsDesktop(context: Context): Boolean =
        HelperOffers.desktop(helperConnected, supportsMouse, DesktopMode.of(context))

    /**
     * True when a PC may look after this phone's apps through the shell
     * helper (#762): it runs, and NectarLink runs for the phone's main user,
     * whose apps the helper's commands act on. The system service has no
     * such calls. Never in the Play build, where a PC doesn't stop, clear or
     * turn off other apps (not offered, and the helper refuses it too).
     */
    val supportsAppManage: Boolean
        get() = HelperOffers.appManage(
            play = BuildConfig.PLAY,
            connected = helperConnected,
            mainUser = mainUser,
        )

    /**
     * Whether the shell helper runs and the app is connected to it: where it
     * listens counts only while its line is open too ([HelperOffers]).
     */
    private val helperConnected: Boolean
        get() = HelperOffers.connected(hasPort = helper != null, hasLine = input != null)

    /** How a [manageApp] went. */
    enum class ManageReply { DONE, REFUSED, FAILED, UNAVAILABLE }

    /**
     * Has the helper do [action] (one of [NectarlinkServiceContract.APP_ACTIONS])
     * to [pkg] and check it worked. Blocks until it answers, at most
     * [MANAGE_APP_TIMEOUT_MS]: call it off the main thread.
     */
    fun manageApp(action: String, pkg: String): ManageReply {
        if (!PACKAGE.matches(pkg) || action !in NectarlinkServiceContract.APP_ACTIONS) return ManageReply.REFUSED
        val (port, token) = helper ?: return ManageReply.UNAVAILABLE
        return runCatching {
            HelperProof.open(port, token, "MANAGE $action $pkg", PROOF_MS)
                .apply { soTimeout = MANAGE_APP_TIMEOUT_MS }
                .use { socket -> parseManageReply(socket.getInputStream().bufferedReader(Charsets.UTF_8).readLine()) }
        }.getOrElse {
            // Never the package: which apps a phone has is the user's business.
            Log.w(TAG, "can't reach the Elevated helper for an app: ${it.javaClass.simpleName}")
            ManageReply.FAILED
        }
    }

    internal fun parseManageReply(line: String?): ManageReply = when (line?.trim()) {
        InputServer.MANAGE_DONE -> ManageReply.DONE
        InputServer.MANAGE_REFUSED -> ManageReply.REFUSED
        else -> ManageReply.FAILED
    }

    /** One of the main user's apps as the helper lists them for a PC's System apps (#762). */
    data class AllApp(
        val pkg: String,
        val label: String,
        val system: Boolean,
        val removed: Boolean,
        val off: Boolean,
        val noLauncher: Boolean,
    )

    /** An `ALLAPPS` line ([HelperApps.allAppLine]), or null when it isn't one. */
    internal fun parseAllAppLine(line: String): AllApp? {
        val parts = line.split('\t', limit = 3)
        if (parts.size < 2) return null
        val pkg = parts[0].takeIf { PACKAGE.matches(it) } ?: return null
        val marks = parts[1].takeIf { it == "-" || it.all { c -> c in "sron" } } ?: return null
        return AllApp(
            pkg = pkg,
            label = parts.getOrNull(2)?.trim().orEmpty(),
            system = 's' in marks,
            removed = 'r' in marks,
            off = 'o' in marks,
            noLauncher = 'n' in marks,
        )
    }

    /**
     * Every app of the phone's main user, through the shell helper (#762):
     * preinstalled ones, ones without an icon, turned off and removed ones.
     * Null when the helper isn't running or didn't answer.
     */
    fun listAllApps(): List<AllApp>? {
        if (BuildConfig.PLAY) return null
        val (port, token) = helper ?: return null
        return runCatching {
            HelperProof.open(port, token, "ALLAPPS", PROOF_MS)
                .apply { soTimeout = ALL_APPS_TIMEOUT_MS }
                .use { socket ->
                    val out = ArrayList<AllApp>()
                    val seen = HashSet<String>()
                    val reader = socket.getInputStream().bufferedReader(Charsets.UTF_8)
                    while (out.size < HelperApps.MAX_ALL_APPS) {
                        val line = reader.readLine() ?: break
                        parseAllAppLine(line)?.takeIf { seen.add(it.pkg) }?.let(out::add)
                    }
                    out
                }
        }.onFailure {
            // Never a package: which apps a phone has is the user's business.
            Log.w(TAG, "can't list every app: ${it.javaClass.simpleName}")
        }.getOrNull()
    }

    /** Monotonic counter incremented each time a helper process connects. */
    val helperGeneration: Long get() = _helperGeneration.get()

    /** The running helper's [helperGeneration] when a PC started it over adb, so it ends with the cable. */
    val cableHelper: Long? get() = if (helperRunning && usbHelper) helperGeneration else null

    data class SecondaryUserApp(val userId: Int, val profileKind: String, val pkg: String, val label: String)

    internal fun parseSecondaryAppLine(line: String): SecondaryUserApp? {
        val parts = line.split('\t', limit = 4)
        val userId = parts.getOrNull(0)?.toIntOrNull()?.takeIf { it in 1..MAX_APP_USER } ?: return null
        val profileKind = parts.getOrNull(1)?.takeIf { it == "work" || it == "clone" } ?: return null
        val pkg = parts.getOrNull(2)?.takeIf { PACKAGE.matches(it) } ?: return null
        val label = parts.getOrNull(3)?.trim().orEmpty()
        return SecondaryUserApp(userId, profileKind, pkg, label)
    }

    /** Launchable apps in owned unlocked secondary user profiles via the shell helper. */
    fun listSecondaryUserApps(ownerUserId: Int = 0): List<SecondaryUserApp> {
        val (port, token) = helper ?: return emptyList()
        return runCatching {
            HelperProof.open(port, token, "APPS $ownerUserId", PROOF_MS)
                .apply { soTimeout = SECONDARY_APPS_TIMEOUT_MS }
                .use { socket ->
                    val out = ArrayList<SecondaryUserApp>()
                    val reader = socket.getInputStream().bufferedReader(Charsets.UTF_8)
                    var count = 0
                    while (count < MAX_SECONDARY_APPS_LINES) {
                        val line = reader.readLine() ?: break
                        count++
                        parseSecondaryAppLine(line)?.let(out::add)
                    }
                    out
                }
        }.onFailure { Log.w(TAG, "can't list cloned apps", it) }.getOrDefault(emptyList())
    }

    /**
     * Opens an app window: the helper runs [pkg] on a display of its own of
     * [width] × [height] pixels at [dpi], and streams it on the returned
     * stream (packets as [AppDisplay] writes them). Null when Elevated
     * isn't running.
     *
     * With [continues], the window goes on with what the app has open on the
     * phone; with [unlessInFront], it ends at once while the phone shows the
     * app. Both only through the helper: the system service opens it as ever.
     */
    fun openApp(
        pkg: String,
        width: Int,
        height: Int,
        dpi: Int,
        bitrate: Int,
        fps: Int,
        codec: String = "h264",
        userId: Int = 0,
        continues: Boolean = false,
        unlessInFront: Boolean = false,
    ): ElevatedDisplayStream? {
        if (!PACKAGE.matches(pkg) || userId !in 0..MAX_APP_USER) return null
        if (userId == 0 && !(continues && supportsAppContinue) && pkg != DesktopMode.APP) {
            val client = activeService(NectarlinkServiceContract.CAP_APP_VIRTUAL_DISPLAY)
            if (client != null) {
                val session = client.openAppDisplay(pkg, width, height, dpi, bitrate, fps, codec) ?: return null
                val pfd = runCatching { session.videoReadFd }.getOrNull()
                if (pfd == null) {
                    runCatching { session.close() }
                    return null
                }
                return BinderDisplayStream(session, pfd)
            }
        }
        val (port, token) = helper ?: return null
        val command = HelperOffers.windowLine("V $width $height $dpi $bitrate $fps $pkg $codec", userId, continues, unlessInFront)
        return runCatching {
            SocketDisplayStream(HelperProof.open(port, token, command, PROOF_MS))
        }.onFailure { Log.w(TAG, "can't open an app window", it) }.getOrNull()
    }

    /**
     * Opens a full-screen mirror stream (`pkg == "-"`) via the Elevated shell
     * helper or system service without requiring a MediaProjection consent prompt on the phone.
     */
    fun openScreen(
        width: Int,
        height: Int,
        dpi: Int,
        bitrate: Int,
        fps: Int,
        codec: String = "h264",
    ): ElevatedDisplayStream? {
        val client = activeService(NectarlinkServiceContract.CAP_SCREEN_MIRROR)
        if (client != null) {
            val session = client.openScreenMirror(width, height, dpi, bitrate, fps, codec) ?: return null
            val pfd = runCatching { session.videoReadFd }.getOrNull()
            if (pfd == null) {
                runCatching { session.close() }
                return null
            }
            return BinderDisplayStream(session, pfd)
        }
        val (port, token) = helper ?: return null
        return runCatching {
            SocketDisplayStream(HelperProof.open(port, token, "V $width $height $dpi $bitrate $fps - $codec", PROOF_MS))
        }.onFailure { Log.w(TAG, "can't open Elevated screen mirror", it) }.getOrNull()
    }

    /**
     * Writes [line] to the helper. Goes through [offMain] in order unless
     * already running there, so neither Android's main thread nor the core's
     * Tokio worker threads block on loopback socket writes.
     */
    private fun send(writer: Writer, line: String): Boolean {
        if (Thread.currentThread() !== offMain.sender) {
            return offMain.post(HelperLine(writer, line) { sendNow(writer, it) })
        }
        return sendNow(writer, line)
    }

    /** [send], waiting up to [waitMs] until it's written: after all that was sent before it, such as the last pointer's end. */
    private fun sendInOrder(writer: Writer, line: String, waitMs: Long): Boolean {
        if (Thread.currentThread() === offMain.sender) return sendNow(writer, line)
        val written = java.util.concurrent.CompletableFuture<Boolean>()
        offMain.execute { written.complete(sendNow(writer, line)) }
        return runCatching { written.get(waitMs, java.util.concurrent.TimeUnit.MILLISECONDS) }.getOrDefault(false)
    }

    /** Everything for the helper, in order, off the caller's thread ([HelperOutbox]). */
    private val offMain = HelperOutbox(onFull = ::helperStoppedReading)

    /** Too much waits for the helper: it doesn't read any more. Its connection closes, as when it stops, and it starts again. */
    private fun helperStoppedReading() {
        val local = socket ?: return
        if (stoppedReading === local) return
        stoppedReading = local
        Log.w(TAG, "the helper stopped reading: starting it again")
        // Its reader ends on this, and does what ends the helper. Off this thread, which may be Android's main one.
        scope.launch {
            retireKeptHelper()
            if (socket === local) runCatching { local.close() }
        }
    }

    /** The connection [helperStoppedReading] already closes. */
    @Volatile private var stoppedReading: java.net.Socket? = null

    /** Held for each write to the helper, so lines never mix. */
    private val writeLock = java.util.concurrent.locks.ReentrantLock()

    /**
     * Writes [line] to the helper now. With [waitMs], gives up (false) when
     * another write still holds the line by then, as when the helper hangs.
     */
    private fun sendNow(writer: Writer, line: String, waitMs: Long? = null): Boolean {
        if (!HelperOffers.sendable(line)) {
            // Refused here, not by the helper: it stays connected (#528).
            Log.w(TAG, "not sending a line with a line break to the helper")
            return false
        }
        if (waitMs == null) {
            writeLock.lock()
        } else if (!writeLock.tryLock(waitMs, java.util.concurrent.TimeUnit.MILLISECONDS)) {
            Log.i(TAG, "the helper is busy")
            return false
        }
        return try {
            writer.write(line + "\n")
            writer.flush()
            true
        } catch (e: Exception) {
            Log.i(TAG, "the input helper went away", e)
            if (input === writer) input = null
            false
        } finally {
            writeLock.unlock()
        }
    }

    private val PACKAGE = Regex("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+")

    private const val POINTER_START_MS = 5_000L
    private const val POINTER_WHERE_MS = 2_000L
    private const val SECONDARY_APPS_TIMEOUT_MS = 5_000
    /** How long the helper gets to list and name every app (#762); the PC waits 30 s. */
    private const val ALL_APPS_TIMEOUT_MS = 25_000
    private const val MAX_APP_USER = 100_000
    private const val MAX_SECONDARY_APPS_LINES = 4096
    /** Changing the phone's messages is a few shell commands, and a long conversation takes a while. */
    private const val SMS_WRITE_MS = 30_000L
    /** Setting the clipboard is one call; a helper that takes longer is stuck or gone. */
    private const val CLIPBOARD_WRITE_MS = 2_000L
    /** Reading the clipboard is one call; a helper that takes longer is stuck or gone. */
    private const val CLIPBOARD_READ_MS = 2_000L
    /** Room on a clip's line for what isn't the clip: the command, its number, the display. */
    private const val CLIP_LINE_WORDS = 64
    /** How long stopping waits for the helper to take the last lines, before its connection closes anyway. */
    private const val STOP_MS = 500L
    /** Compiling NectarLink takes up to a minute, longer on a slow phone. */
    private const val COMPILE_MS = 5 * 60_000L
    /** Fetching a copied image over loopback from the helper (#1499). */
    private const val CLIPBOARD_IMAGE_FETCH_MS = 10_000

    private val keys = mapOf(
        "back" to KeyEvent.KEYCODE_BACK,
        "home" to KeyEvent.KEYCODE_HOME,
        "lock" to KeyEvent.KEYCODE_SLEEP,
        "recents" to KeyEvent.KEYCODE_APP_SWITCH,
        "enter" to KeyEvent.KEYCODE_ENTER,
        "backspace" to KeyEvent.KEYCODE_DEL,
        "delete" to KeyEvent.KEYCODE_FORWARD_DEL,
        "left" to KeyEvent.KEYCODE_DPAD_LEFT,
        "right" to KeyEvent.KEYCODE_DPAD_RIGHT,
        "up" to KeyEvent.KEYCODE_DPAD_UP,
        "down" to KeyEvent.KEYCODE_DPAD_DOWN,
        "tab" to KeyEvent.KEYCODE_TAB,
        // Text fields copy and cut on these, as on a keyboard's Copy and Cut keys.
        "copy" to KeyEvent.KEYCODE_COPY,
        "cut" to KeyEvent.KEYCODE_CUT,
    )

    /** Pixels in a dp on the phone's screen, at the display size the user picked. */
    private fun density(): Float = context.resources.displayMetrics.density

    /** The screen's size in pixels, as it's turned now. */
    private fun screen(): Pair<Float, Float> =
        PhoneDisplay.size(context).let { (w, h) -> w.toFloat() to h.toFloat() }

    private const val ADB_WIFI = "adb_wifi_enabled"
    /** How long after Wireless debugging went off Elevated looks whether the network changed. */
    private const val DECLINE_SETTLE_MS = 3_000L
    private const val DISCOVERY_MS = 10_000L
    private const val LOOPBACK_RETRY_MS = 700L
    private const val PAIR_MS = 6_000L
    private const val CONNECT_MS = 10_000L
    /** How long to go on trying ports that answer like wireless debugging, one after another. */
    private const val CONNECT_ANY_MS = 30_000L
    /** How long one command may take on an adb connection, or one grant. */
    private const val COMMAND_MS = 10_000L
    /** How long the helper may take to say it's ready; its own grants come before that. */
    private const val READY_MS = 20_000L
    /** How long a `su` command may take; the first one waits for the root manager's prompt. */
    private const val SU_WAIT_S = 30L
    /** How many of the root helper's first stderr lines are kept, to tell why it stopped. */
    private const val SAID_KEPT = 20
    /** How long to wait for what a `su` command or the root helper said, once it ended. */
    private const val SAID_WAIT_MS = 2_000L
    /**
     * Waits between attempts to start again; the last one repeats. Up to 10
     * minutes: a network change or wireless debugging coming on tries at once
     * anyway, and each try looks through thousands of ports.
     */
    private val RETRY_MS = longArrayOf(2_000L, 5_000L, 10_000L, 20_000L, 40_000L, 60_000L, 120_000L, 300_000L, 600_000L)
}
