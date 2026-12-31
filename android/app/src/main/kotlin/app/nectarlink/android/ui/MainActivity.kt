// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.annotation.SuppressLint
import android.content.Intent
import android.os.Bundle
import android.view.KeyEvent
import android.view.MotionEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.HarmonyOs
import app.nectarlink.android.mirror.AssistListing
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.android.ui.pairing.PairingLinkDialog
import app.nectarlink.android.ui.remote.AdminPromptHost
import app.nectarlink.android.ui.remote.LocalPhysicalGamepadHost
import app.nectarlink.android.ui.remote.PhysicalGamepadEventHandler
import app.nectarlink.android.ui.remote.PhysicalGamepadInputHost
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.remote.pages.VolumeButtons
import app.nectarlink.android.ui.theme.LocalBackdropCovers
import app.nectarlink.android.ui.theme.NectarlinkTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Whether Recents opens the app again after Back closed it. Android then hands over the intent that
 * once started it, such as a widget's Control PC or a chat's notification: that was answered already.
 */
internal fun reopenedFromRecents(intent: Intent?): Boolean =
    intent != null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0

class MainActivity : ComponentActivity(), PhysicalGamepadInputHost {
    @Volatile
    private var volumeButtons: VolumeButtons? = null
    private val gamepadHandlers = ArrayList<Pair<Any, PhysicalGamepadEventHandler>>()
    private var volumeKeyTick by mutableIntStateOf(0)
    private var requestedRemotePc by mutableStateOf<String?>(null)
    private var requestedRemoteMode by mutableStateOf(RemoteMode.Touchpad)
    private var requestedDeckPc by mutableStateOf<String?>(null)
    private var requestedRecordPc by mutableStateOf<String?>(null)

    /**
     * A pairing link that arrived from outside the app (a web page, another app, the system
     * camera). Pairing waits for the user to confirm, and then to compare a code: any app or
     * site can send such a link, and pairing lets that PC use much of this phone.
     */
    private var pendingPairingLink by mutableStateOf<String?>(null)
    private var requestedWebcamPc by mutableStateOf<String?>(null)
    private var requestedWebcamAutoStart by mutableStateOf(false)
    private var requestedWebcamHeight by mutableStateOf<Int?>(null)
    private var requestedWebcamCamera by mutableStateOf<String?>(null)
    private var requestedOpenUpdate by mutableStateOf(false)

    /** The star ask was posted as the app opened: the Discord card waits for another time. */
    private var starAskedNow by mutableStateOf(true)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val core = (application as NectarlinkApplication).core
        val preferences = Preferences(this)
        // Defer startup PackageManager/SharedPreferences/AlarmManager checks off the main thread.
        lifecycleScope.launch(Dispatchers.IO) {
            // One ask at a time: the Discord card waits while the star ask is new.
            val asked = StarNotification.onAppOpened(this@MainActivity)
            runCatching {
                val info = packageManager.getPackageInfo(packageName, 0)
                preferences.armCommunityInvite(updated = info.lastUpdateTime > info.firstInstallTime)
            }
            withContext(Dispatchers.Main.immediate) {
                starAskedNow = asked
            }
            WhatsNew.onAppOpened(this@MainActivity)
        }

        if (savedInstanceState != null) {
            pendingPairingLink = savedInstanceState.getString(STATE_PENDING_PAIRING_LINK)
        } else if (!reopenedFromRecents(intent)) {
            handlePairingLink(intent)
            handleScreenIntent(intent)
            handleReportsIntent(intent)
            handleChatIntent(intent)
            handlePermissionAskIntent(intent)
            handleProximityIntent(intent)
            handleUpdateIntent(intent)
            handleSettingsFileIntent(intent)
        }

        setContent {
            val appearance by preferences.appearance.collectAsStateWithLifecycle()
            val state by core.state.collectAsStateWithLifecycle()
            val lifecycleOwner = LocalLifecycleOwner.current
            // Stay reachable in the background while a PC is paired.
            LaunchedEffect(lifecycleOwner, state.devices.isNotEmpty(), state.status is CoreStatus.Ready) {
                if (state.devices.isNotEmpty()) {
                    lifecycleOwner.lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                        if (lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) {
                            ConnectionService.start(this@MainActivity, fromForeground = true)
                        }
                    }
                } else if (state.status is CoreStatus.Ready) {
                    ConnectionService.stop(this@MainActivity)
                }
            }
            LaunchedEffect(state.ringingPeer) {
                if (state.ringingPeer != null) startActivity(RingActivity.intent(this@MainActivity))
            }
            val backdropCovers = remember { mutableIntStateOf(0) }
            NectarlinkTheme(
                appearance = if (backdropCovers.intValue > 0) appearance.copy(combMotion = false) else appearance,
                mediaSeedColor = state.activeMediaColor,
                backdrop = true,
            ) {
                CompositionLocalProvider(LocalPhysicalGamepadHost provides this@MainActivity, LocalBackdropCovers provides backdropCovers) {
                // Every screen sits on the theme's background, not the
                // window's (which can't follow the app's own light/dark choice).
                Surface(color = MaterialTheme.colorScheme.background) {
                    val disclosure by Disclosures.asking.collectAsState()
                    var notificationsDone by rememberSaveable { mutableStateOf(false) }
                    val prompt = startupPrompt(
                        disclosing = disclosure != null,
                        pairingLink = pendingPairingLink != null,
                        notifications = state.devices.isNotEmpty() && !notificationsDone,
                    )
                    App(
                        core = core,
                        holdPermissionPrompts = prompt != null,
                        state = state,
                        appearance = appearance,
                        preferences = preferences,
                        onQuitApp = {
                            val stopped = (application as NectarlinkApplication).quitApp()
                            lifecycleScope.launch {
                                stopped.join()
                                finishAndRemoveTask()
                            }
                        },
                        starAskedNow = starAskedNow,
                        requestedRemotePc = requestedRemotePc,
                        requestedRemoteMode = requestedRemoteMode,
                        onRemoteConsumed = { requestedRemotePc = null },
                        requestedDeckPc = requestedDeckPc,
                        onDeckConsumed = { requestedDeckPc = null },
                        requestedRecordPc = requestedRecordPc,
                        onRecordConsumed = { requestedRecordPc = null },
                        requestedWebcamPc = requestedWebcamPc,
                        requestedWebcamAutoStart = requestedWebcamAutoStart,
                        requestedWebcamHeight = requestedWebcamHeight,
                        requestedWebcamCamera = requestedWebcamCamera,
                        onWebcamConsumed = {
                            requestedWebcamPc = null
                            requestedWebcamAutoStart = false
                            requestedWebcamHeight = null
                            requestedWebcamCamera = null
                        },
                        onVolumeButtons = { volumeButtons = it },
                        volumeKeyTick = volumeKeyTick,
                        requestedOpenUpdate = requestedOpenUpdate,
                        onOpenUpdateConsumed = { requestedOpenUpdate = false },
                    )
                    // What's shared, before Android's own prompt for it (Google Play build).
                    disclosure?.let { DisclosureHost(it) }
                    PermissionPromptHost(core::refreshNotificationAccess)
                    AdminPromptHost(core) { pcId -> state.nameOf(pcId) ?: pcId.take(8) }
                    PhotoPlaceRequest(free = prompt == null, core::refreshNotificationAccess)
                    val askNotifications = prompt == StartupPrompt.Notifications
                    val requestNotifications = rememberNotificationRequest(hold = !askNotifications) {
                        notificationsDone = true
                        core.refreshNotificationAccess()
                    }
                    LaunchedEffect(askNotifications) {
                        if (askNotifications) requestNotifications()
                    }
                    pendingPairingLink?.let { link ->
                        var confirmed by rememberSaveable(link) { mutableStateOf(false) }
                        val clearPending = {
                            pendingPairingLink = null
                            if (intent?.action == Intent.ACTION_VIEW) {
                                setIntent(Intent(this@MainActivity, MainActivity::class.java))
                            }
                        }
                        if (confirmed) {
                            if (askingForNetwork(core::refreshNotificationAccess, hold = disclosure != null)) {
                                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) { NetworkReasonPage() }
                            } else {
                                LaunchedEffect(link) {
                                    clearPending()
                                    if (PairingLinks(this@MainActivity).consume(link)) core.joinFromOutside(link)
                                }
                            }
                        } else if (prompt == StartupPrompt.PairingLink) {
                            PairingLinkDialog(
                                name = remember(link) { pairingLinkName(link) },
                                onPair = { confirmed = true },
                                onCancel = clearPending,
                            )
                        }
                    }
                }
                }
            }
        }
    }

    override fun registerGamepadHandler(token: Any, handler: PhysicalGamepadEventHandler) {
        gamepadHandlers.removeAll { it.first === token }
        gamepadHandlers.add(token to handler)
    }

    override fun unregisterGamepadHandler(token: Any) {
        gamepadHandlers.removeAll { it.first === token }
    }

    // Overriding Activity's own public dispatchKeyEvent; ComponentActivity only re-marks it @RestrictTo.
    @SuppressLint("RestrictedApi")
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val top = gamepadHandlers.lastOrNull()?.second
        if (top != null && top.onKeyEvent(event)) return true
        return super.dispatchKeyEvent(event)
    }

    override fun dispatchGenericMotionEvent(ev: MotionEvent): Boolean {
        val top = gamepadHandlers.lastOrNull()?.second
        if (top != null && top.onGenericMotionEvent(ev)) return true
        return super.dispatchGenericMotionEvent(ev)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) (application as NectarlinkApplication).core.onWindowFocused()
    }

    override fun onResume() {
        super.onResume()
        Preferences.applyHideFromRecents(this, Preferences.isHideFromRecents(this))
        // Back from Settings, maybe with notification access changed, or
        // (HarmonyOS, #541) from the accessibility settings with Assist still off.
        HarmonyOs.noteResumed(this)
        // Back from turning Assist on, or not: hidden again if it's still off (#931).
        AssistListing.onAppResumed(this)
        val app = application as NectarlinkApplication
        // Back from Android's settings (app info, battery, restricted settings, a
        // permission prompt): every access is read again, so nothing shows stale.
        app.core.refreshNotificationAccess()
        // Notifications allowed after pairing: the Connected notification went out before.
        ConnectionService.repostIfAllowedNow(this)
        // Opened after the phone stopped looking for its PCs: look again (#397).
        app.core.retryReconnecting()
        if (app.updater.enabled) {
            // Back from allowing installs: the update the user started carries on.
            app.updater.onAppResumed()
            lifecycleScope.launch { app.updater.updateIfDue() }
        }
    }

    override fun onPause() {
        super.onPause()
        // Back in NectarLink on the way to turning Assist on, and off again:
        // maybe back to Android's settings, so it stays listed a while (#892).
        AssistListing.onAppPaused(this)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(STATE_PENDING_PAIRING_LINK, pendingPairingLink)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handlePairingLink(intent, again = true)
        handleScreenIntent(intent)
        handleReportsIntent(intent)
        handleChatIntent(intent)
        handlePermissionAskIntent(intent)
        handleProximityIntent(intent)
        handleUpdateIntent(intent)
        handleSettingsFileIntent(intent)
    }

    /**
     * Another phone's settings opened with NectarLink, from the notification of a file a PC
     * sent or from a files app: Settings shows what it would change and asks (#1709).
     */
    private fun handleSettingsFileIntent(intent: Intent?) {
        if (intent?.action != Intent.ACTION_VIEW || intent.type != app.nectarlink.android.settings.SettingsFile.MIME) return
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        val file = intent.data?.takeIf { it.scheme == "content" } ?: return
        app.nectarlink.android.settings.SettingsFileOpens.requestOpen(file.toString())
    }

    /** An "update available" notification: Settings › Help and about opens at the update card. */
    private fun handleUpdateIntent(intent: Intent?) {
        if (intent?.getBooleanExtra(EXTRA_OPEN_UPDATE, false) != true) return
        intent.removeExtra(EXTRA_OPEN_UPDATE)
        val updater = (application as NectarlinkApplication).updater
        if (updater.enabled) {
            requestedOpenUpdate = true
            updater.onUpdateNotificationOpened()
        }
    }

    /** A PC's ask to allow something: where to allow it opens. */
    private fun handlePermissionAskIntent(intent: Intent?) {
        val name = intent?.getStringExtra(app.nectarlink.android.notifications.PermissionAsks.EXTRA_OPEN_TARGET) ?: return
        intent.removeExtra(app.nectarlink.android.notifications.PermissionAsks.EXTRA_OPEN_TARGET)
        val row = intent.getStringExtra(app.nectarlink.android.notifications.PermissionAsks.EXTRA_OPEN_ROW)
        val pc = intent.getStringExtra(app.nectarlink.android.notifications.PermissionAsks.EXTRA_OPEN_PC)
        intent.removeExtra(app.nectarlink.android.notifications.PermissionAsks.EXTRA_OPEN_ROW)
        intent.removeExtra(app.nectarlink.android.notifications.PermissionAsks.EXTRA_OPEN_PC)
        val target = GuideHighlightTarget.entries.firstOrNull { it.name == name } ?: return
        app.nectarlink.android.notifications.PermissionAsks.requestOpen(
            app.nectarlink.android.notifications.PermissionAsks.Ask(target, row, pc),
        )
    }

    /** A PC's "Ask on phone" (#862): Settings opens that PC's away limits. */
    private fun handleProximityIntent(intent: Intent?) {
        val pc = intent?.getStringExtra(app.nectarlink.android.proximity.ProximitySettingsAsks.EXTRA_OPEN_PC) ?: return
        intent.removeExtra(app.nectarlink.android.proximity.ProximitySettingsAsks.EXTRA_OPEN_PC)
        app.nectarlink.android.proximity.ProximitySettingsAsks.requestOpen(pc)
    }

    /** A note's notification: the chat with that device opens. */
    private fun handleChatIntent(intent: Intent?) {
        val id = intent?.getStringExtra(app.nectarlink.android.chat.ChatNotifications.EXTRA_OPEN_CHAT) ?: return
        intent.removeExtra(app.nectarlink.android.chat.ChatNotifications.EXTRA_OPEN_CHAT)
        app.nectarlink.android.chat.ChatNotifications.requestOpen(id)
    }

    /** A notification about a sent report: Your reports opens at it. */
    private fun handleReportsIntent(intent: Intent?) {
        val rid = intent?.getStringExtra(app.nectarlink.android.diag.ReportNotices.EXTRA_OPEN_REPORTS) ?: return
        intent.removeExtra(app.nectarlink.android.diag.ReportNotices.EXTRA_OPEN_REPORTS)
        app.nectarlink.android.diag.ReportNotices.requestOpen(rid)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (volumeButtons?.takes(keyCode) == true) {
            if (volumeButtons?.press(keyCode, again = (event?.repeatCount ?: 0) > 0) == true) volumeKeyTick++
            return true
        }
        return super.onKeyDown(keyCode, event)
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent?): Boolean {
        if (volumeButtons?.takes(keyCode) == true) return true
        return super.onKeyUp(keyCode, event)
    }

    /** A screen one of the app's own notifications, tiles or shortcuts opens. A link says nothing about it. */
    private fun handleScreenIntent(intent: Intent?) {
        if (intent == null || intent.action == Intent.ACTION_VIEW) return
        handleRemoteIntent(intent)
        handleDeckIntent(intent)
        handleRecordIntent(intent)
        handleWebcamIntent(intent)
    }

    private fun handleRemoteIntent(intent: Intent?) {
        val pc = intent?.getStringExtra("remote_pc") ?: return
        val mode = intent.getStringExtra("remote_mode")
        requestedRemoteMode = when {
            mode.equals("presentation", ignoreCase = true) -> RemoteMode.Presentation
            mode.equals("air", ignoreCase = true) ||
                mode.equals("air_mouse", ignoreCase = true) ||
                mode.equals("airmouse", ignoreCase = true) -> RemoteMode.AirMouse
            else -> RemoteMode.Touchpad
        }
        requestedRemotePc = pc
    }

    private fun handleDeckIntent(intent: Intent?) {
        val pc = intent?.getStringExtra("deck_pc") ?: return
        requestedDeckPc = pc
    }

    private fun handleRecordIntent(intent: Intent?) {
        val pc = intent?.getStringExtra("record_pc") ?: return
        requestedRecordPc = pc
    }

    private fun handleWebcamIntent(intent: Intent?) {
        val pc = intent?.getStringExtra("webcam_pc") ?: return
        // Auto-start only for our own request notification (see WebcamRequests).
        requestedWebcamAutoStart = intent.getBooleanExtra("webcam_auto_start", false) &&
            !app.nectarlink.android.mirror.PcInput.answeredByPc(this) &&
            app.nectarlink.android.webcam.WebcamRequests.consumeAutoStartToken(intent.getStringExtra("webcam_token"))
        requestedWebcamHeight = intent.getIntExtra("webcam_height", 0).takeIf { it > 0 }
        requestedWebcamCamera = intent.getStringExtra("webcam_camera")
        requestedWebcamPc = pc
    }

    /**
     * A PC's pairing QR code opened from another app (e.g. the camera).
     * Each link holds a one-time secret, so a link is used once: Android
     * re-delivers the original intent when the task is restored or reopened
     * from Recents, and that must not start a stale pairing. Opened [again]
     * while the app runs, it's the user scanning the code once more: it asks
     * again, as the PC shows the same code until pairing worked.
     */
    private fun handlePairingLink(intent: Intent?, again: Boolean = false) {
        val link = intent?.takeIf { it.action == Intent.ACTION_VIEW }?.dataString ?: return
        if (!link.startsWith("nectarlink://pair?")) return
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        val links = PairingLinks(this)
        if (again) links.forget(link) else if (links.isUsed(link)) return
        pendingPairingLink = link
    }

    companion object {
        const val EXTRA_OPEN_UPDATE = "open_update"
        private const val STATE_PENDING_PAIRING_LINK = "pending_pairing_link"
    }
}

