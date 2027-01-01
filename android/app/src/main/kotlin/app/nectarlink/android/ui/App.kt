// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.ui.home.LocalOnOwnHotspot
import app.nectarlink.android.ui.pairing.PairingActions
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.remote.pages.VolumeButtons
import app.nectarlink.android.ui.settings.CrashSend
import app.nectarlink.android.ui.settings.awayLinkFor
import app.nectarlink.android.ui.settings.importLink
import app.nectarlink.android.ui.settings.updateLink
import app.nectarlink.android.ui.settings.wifiLinkFor
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.walkthrough.resolveStartupWalkthrough
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.withContext

/**
 * The app's root: where it is ([AppNav]), what opens a screen from outside (intents, asks,
 * notifications), and [AppShell], which shows the screen for that place.
 */
@Composable
internal fun App(
    core: Core,
    holdPermissionPrompts: Boolean,
    state: CoreState,
    appearance: Appearance,
    preferences: Preferences,
    onQuitApp: () -> Unit,
    starAskedNow: Boolean,
    requestedRemotePc: String?,
    requestedRemoteMode: RemoteMode,
    onRemoteConsumed: () -> Unit,
    requestedDeckPc: String?,
    onDeckConsumed: () -> Unit,
    requestedRecordPc: String?,
    onRecordConsumed: () -> Unit,
    requestedWebcamPc: String?,
    requestedWebcamAutoStart: Boolean,
    requestedWebcamHeight: Int?,
    requestedWebcamCamera: String?,
    onWebcamConsumed: () -> Unit,
    /** The PC the volume buttons turn slides on now, or null. */
    onVolumeButtons: (VolumeButtons?) -> Unit,
    volumeKeyTick: Int,
    requestedOpenUpdate: Boolean,
    onOpenUpdateConsumed: () -> Unit,
) = CompositionLocalProvider(
    LocalHoldPermissionPrompts provides holdPermissionPrompts,
    LocalOnOwnHotspot provides state.onOwnHotspot,
) {
    val nav = rememberAppNav()
    val reportsAsked by app.nectarlink.android.diag.ReportNotices.open.collectAsStateWithLifecycle()
    LaunchedEffect(reportsAsked) {
        reportsAsked?.let {
            nav.clearSubScreens(core)
            nav.yourReports = it
            app.nectarlink.android.diag.ReportNotices.opened()
        }
    }
    val crash = rememberCrashCardState(ready = state.status is CoreStatus.Ready)
    AskedScreens(core = core, nav = nav, requestedOpenUpdate = requestedOpenUpdate, onOpenUpdateConsumed = onOpenUpdateConsumed)
    val walkthroughPersistence by preferences.walkthrough.collectAsStateWithLifecycle()
    val startupWalkthrough = remember(walkthroughPersistence, state.devices.isNotEmpty(), nav.activeFirstRunWalkthrough) {
        resolveStartupWalkthrough(
            persistence = walkthroughPersistence,
            hasPairedDevices = state.devices.isNotEmpty(),
            walkthroughAlreadyActive = nav.activeFirstRunWalkthrough,
        )
    }
    LaunchedEffect(state.status, startupWalkthrough.showWalkthrough, walkthroughPersistence.completed) {
        if (walkthroughPersistence.completed) {
            nav.activeFirstRunWalkthrough = false
        } else if (state.status is CoreStatus.Ready && startupWalkthrough.showWalkthrough) {
            nav.activeFirstRunWalkthrough = true
        }
    }
    LaunchedEffect(state.status, startupWalkthrough.markCompletedAutomatically) {
        if (state.status is CoreStatus.Ready && startupWalkthrough.markCompletedAutomatically) {
            preferences.updateWalkthrough { it.copy(completed = true) }
        }
    }
    val snackbar = rememberAppSnackbar(core)

    RequestedScreens(
        core = core,
        nav = nav,
        state = state,
        requestedRemotePc = requestedRemotePc,
        requestedRemoteMode = requestedRemoteMode,
        onRemoteConsumed = onRemoteConsumed,
        requestedDeckPc = requestedDeckPc,
        onDeckConsumed = onDeckConsumed,
        requestedRecordPc = requestedRecordPc,
        onRecordConsumed = onRecordConsumed,
        requestedWebcamPc = requestedWebcamPc,
        requestedWebcamAutoStart = requestedWebcamAutoStart,
        requestedWebcamHeight = requestedWebcamHeight,
        requestedWebcamCamera = requestedWebcamCamera,
        onWebcamConsumed = onWebcamConsumed,
    )

    // What the Desk clock keeps while the Deck or the remote is over it; fresh each time it opens.
    val deskSession = rememberSaveable(nav.deskPcId, saver = app.nectarlink.android.ui.desk.DeskSession.Saver) {
        app.nectarlink.android.ui.desk.DeskSession()
    }
    val volumeButtons = nav.volumeButtons ?: nav.deskVolumeButtons
    LaunchedEffect(volumeButtons) { onVolumeButtons(volumeButtons) }

    val actions = remember(core) {
        object : PairingActions {
            override fun visible(open: Boolean) = core.setPairingScreenOpen(open)
            override fun join(link: String) = core.joinWithLink(link)
            override fun pairNearby(id: String) = core.pairNearby(id)
            override fun confirm(matches: Boolean) = core.confirmCode(matches)
            override fun compareAsk() = core.comparePairingAsk()
            override fun ignoreAsk() = core.ignorePairingAsk()
            override fun reset() = core.resetPairing()
            override fun tryAgain() = core.tryPairingAgain()
            override fun unreached() = core.pairingUnreached()
            override suspend fun showCode(): String? = core.pairingLink()
        }
    }

    val showWalkthrough = nav.manualWalkthroughOpen ||
        (state.status is CoreStatus.Ready && startupWalkthrough.showWalkthrough)

    val route = nav.route(state, showWalkthrough)
    AppShell(
        route = route,
        below = nav.below(route, state, showWalkthrough),
        core = core,
        state = state,
        nav = nav,
        appearance = appearance,
        preferences = preferences,
        snackbar = snackbar,
        pairingActions = actions,
        walkthroughPersistence = walkthroughPersistence,
        showWhatsNewGuideBanner = startupWalkthrough.showWhatsNewGuideBanner,
        crash = crash,
        deskSession = deskSession,
        starAskedNow = starAskedNow,
        volumeKeyTick = volumeKeyTick,
        onQuitApp = onQuitApp,
    )

    state.queueFullNotice?.let { notice ->
        androidx.compose.material3.AlertDialog(
            onDismissRequest = core::dismissQueueFullNotice,
            title = { Text(notice.title) },
            text = { Text(notice.message) },
            confirmButton = {
                androidx.compose.material3.TextButton(onClick = core::dismissQueueFullNotice) {
                    Text(stringResource(android.R.string.ok))
                }
            },
        )
    }
}

/** The crash card Home shows after a crash, and how far sending its report got. */
@Stable
internal class CrashCardState(val scope: CoroutineScope) {
    var card by mutableStateOf<app.nectarlink.core.CrashCard?>(null)
    var send by mutableStateOf(CrashSend.Idle)
    var fixedIn by mutableStateOf<String?>(null)
}

@Composable
private fun rememberCrashCardState(ready: Boolean): CrashCardState {
    val scope = rememberCoroutineScope()
    val crash = remember { CrashCardState(scope) }
    LaunchedEffect(ready) {
        if (ready) {
            crash.card = withContext(Dispatchers.IO) {
                runCatching { app.nectarlink.core.crashCard(app.nectarlink.android.BuildConfig.VERSION_NAME) }.getOrNull()
            }
            // Already fixed in a newer version? Then the card offers the update.
            if (crash.card != null) {
                crash.fixedIn = withContext(Dispatchers.IO) {
                    runCatching { app.nectarlink.android.diag.Reports.knownFix() }.getOrNull()
                }
            }
        }
    }
    return crash
}

/** Screens a PC or a notification asks for: a permission's place, a chat, Away settings, the update. */
@Composable
private fun AskedScreens(
    core: Core,
    nav: AppNav,
    requestedOpenUpdate: Boolean,
    onOpenUpdateConsumed: () -> Unit,
) {
    // A PC asked to allow something here (perm.ask): go where it's allowed.
    val permissionAsked by app.nectarlink.android.notifications.PermissionAsks.open.collectAsStateWithLifecycle()
    LaunchedEffect(permissionAsked) {
        permissionAsked?.let { ask ->
            nav.clearSubScreens(core)
            nav.showTarget(ask.target, ask.row, ask.pcId)
            app.nectarlink.android.notifications.PermissionAsks.opened()
        }
    }
    val chatAsked by app.nectarlink.android.chat.ChatNotifications.open.collectAsStateWithLifecycle()
    LaunchedEffect(chatAsked) {
        chatAsked?.let {
            nav.clearSubScreens(core)
            nav.chatDeviceId = it
            app.nectarlink.android.chat.ChatNotifications.opened()
        }
    }
    val proximityAsked by app.nectarlink.android.proximity.ProximitySettingsAsks.open.collectAsStateWithLifecycle()
    val appContext = LocalContext.current.applicationContext
    LaunchedEffect(proximityAsked) {
        proximityAsked?.let {
            nav.clearSubScreens(core)
            nav.tab = Tab.Settings
            nav.settingsLink = awayLinkFor(it)
            app.nectarlink.android.proximity.ProximitySettingsAsks.opened()
            app.nectarlink.android.proximity.ProximitySettingsAsks.dismiss(appContext, it)
        }
    }
    val wifiAsked by app.nectarlink.android.wifi.WifiSharing.open.collectAsStateWithLifecycle()
    LaunchedEffect(wifiAsked) {
        wifiAsked?.let {
            nav.clearSubScreens(core)
            nav.tab = Tab.Settings
            nav.settingsLink = wifiLinkFor(it)
            app.nectarlink.android.wifi.WifiSharing.opened()
        }
    }
    // A settings file opened with NectarLink: Settings reads it and asks (SettingsFileGroup).
    val settingsFile by app.nectarlink.android.settings.SettingsFileOpens.open.collectAsStateWithLifecycle()
    LaunchedEffect(settingsFile) {
        if (settingsFile != null) {
            nav.clearSubScreens(core)
            nav.tab = Tab.Settings
            nav.settingsLink = importLink()
        }
    }
    LaunchedEffect(requestedOpenUpdate) {
        if (requestedOpenUpdate) {
            nav.clearSubScreens(core)
            nav.tab = Tab.Settings
            nav.settingsLink = updateLink()
            onOpenUpdateConsumed()
        }
    }
}

/** The app's snackbar, with the core's messages, queued sends (with Undo) and clip suggestions. */
@Composable
private fun rememberAppSnackbar(core: Core): SnackbarHostState {
    val snackbar = remember { SnackbarHostState() }
    val undoLabel = stringResource(R.string.send_queue_undo)
    LaunchedEffect(Unit) { core.messages.collect { snackbar.showSnackbar(it) } }
    LaunchedEffect(undoLabel) {
        core.queuedNotices.collectLatest { notice ->
            val result = snackbar.showSnackbar(
                message = notice.message,
                actionLabel = undoLabel,
                duration = androidx.compose.material3.SnackbarDuration.Short,
            )
            if (result == androidx.compose.material3.SnackbarResult.ActionPerformed) {
                if (notice.queueId != null) {
                    core.cancelQueueItem(notice.queueId)
                } else if (notice.peerId != null) {
                    core.cancelAllQueueItems(notice.peerId)
                }
            }
        }
    }
    LaunchedEffect(Unit) {
        core.clipSuggestions.collectLatest { notice ->
            val result = snackbar.showSnackbar(
                message = notice.message,
                actionLabel = notice.actionLabel,
                duration = androidx.compose.material3.SnackbarDuration.Short,
            )
            if (result == androidx.compose.material3.SnackbarResult.ActionPerformed) {
                core.runClipSuggestion(notice.suggestion)
            }
        }
    }
    return snackbar
}

/** A PC's feature asked for by an intent (a shortcut, a notification, a tile): opens once its PC is known. */
@Composable
private fun RequestedScreens(
    core: Core,
    nav: AppNav,
    state: CoreState,
    requestedRemotePc: String?,
    requestedRemoteMode: RemoteMode,
    onRemoteConsumed: () -> Unit,
    requestedDeckPc: String?,
    onDeckConsumed: () -> Unit,
    requestedRecordPc: String?,
    onRecordConsumed: () -> Unit,
    requestedWebcamPc: String?,
    requestedWebcamAutoStart: Boolean,
    requestedWebcamHeight: Int?,
    requestedWebcamCamera: String?,
    onWebcamConsumed: () -> Unit,
) {
    LaunchedEffect(requestedRemotePc, state.devices) {
        val req = requestedRemotePc ?: return@LaunchedEffect
        val target = state.device(req)?.id
        if (target != null) {
            nav.clearSubScreens(core)
            nav.remoteInitialMode = requestedRemoteMode
            nav.remoteInitialGamepad = false
            nav.remotePcId = target
            onRemoteConsumed()
        }
    }

    LaunchedEffect(requestedDeckPc, state.devices) {
        val req = requestedDeckPc ?: return@LaunchedEffect
        val target = state.device(req)?.id
        if (target != null) {
            nav.clearSubScreens(core)
            nav.deckPcId = target
            onDeckConsumed()
        }
    }

    LaunchedEffect(requestedRecordPc, state.devices) {
        val req = requestedRecordPc ?: return@LaunchedEffect
        val target = state.device(req)?.id
        if (target != null) {
            nav.clearSubScreens(core)
            nav.recordPcId = target
            onRecordConsumed()
        }
    }

    LaunchedEffect(requestedWebcamPc, state.devices) {
        val req = requestedWebcamPc ?: return@LaunchedEffect
        val target = state.device(req)?.id
        if (target != null) {
            nav.clearSubScreens(core)
            nav.webcamAutoStart = requestedWebcamAutoStart
            nav.webcamInitialHeight = requestedWebcamHeight
            nav.webcamInitialCamera = requestedWebcamCamera
            nav.webcamPcId = target
            onWebcamConsumed()
        }
    }
}
