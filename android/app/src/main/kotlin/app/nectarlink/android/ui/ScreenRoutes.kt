// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Scaffold
import androidx.compose.material3.ScaffoldDefaults
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.deck.DeckScreen
import app.nectarlink.android.ui.desk.DeskSession
import app.nectarlink.android.ui.guide.FeaturesGuideScreen
import app.nectarlink.android.ui.kit.NectarSnackbarHost
import app.nectarlink.android.ui.pairing.PairingActions
import app.nectarlink.android.ui.pairing.PairingScreen
import app.nectarlink.android.ui.recorder.RecorderScreen
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.CoversBackdrop
import app.nectarlink.android.ui.walkthrough.WalkthroughPersistence
import app.nectarlink.android.ui.walkthrough.WalkthroughScreen
import app.nectarlink.android.ui.walkthrough.WalkthroughStep
import app.nectarlink.android.ui.webcam.WebcamScreen

/** The first-run walkthrough, or the one opened again from Settings or the guide. */
@Composable
internal fun WalkthroughRoute(
    core: Core,
    state: CoreState,
    nav: AppNav,
    preferences: Preferences,
    snackbar: SnackbarHostState,
    pairingActions: PairingActions,
    walkthroughPersistence: WalkthroughPersistence,
) {
    Scaffold(
        snackbarHost = { NectarSnackbarHost(snackbar) },
    ) { padding ->
        WalkthroughScreen(
            state = state,
            step = walkthroughPersistence.currentStep,
            pairingActions = pairingActions,
            onStepChange = { nextStep ->
                preferences.updateWalkthrough { it.goToStep(nextStep) }
            },
            onSkip = {
                core.resetPairing()
                nav.pairing = false
                nav.manualWalkthroughOpen = false
                nav.activeFirstRunWalkthrough = false
                preferences.updateWalkthrough { it.copy(completed = true) }
            },
            onFinishToHome = {
                core.resetPairing()
                nav.pairing = false
                nav.manualWalkthroughOpen = false
                nav.activeFirstRunWalkthrough = false
                nav.tab = Tab.Home
                preferences.updateWalkthrough {
                    it.copy(completed = true, currentStepIndex = WalkthroughStep.Done.index)
                }
            },
            onOpenFeaturesGuide = {
                core.resetPairing()
                nav.pairing = false
                nav.manualWalkthroughOpen = false
                nav.activeFirstRunWalkthrough = false
                nav.featuresGuideOpen = true
                preferences.updateWalkthrough {
                    it.copy(completed = true, currentStepIndex = WalkthroughStep.Done.index)
                }
            },
            onAccessChanged = core::refreshNotificationAccess,
            modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding),
        )
    }
}

@Composable
internal fun FeaturesGuideRoute(
    core: Core,
    state: CoreState,
    nav: AppNav,
    preferences: Preferences,
    snackbar: SnackbarHostState,
) {
    Scaffold(
        snackbarHost = { NectarSnackbarHost(snackbar) },
    ) { padding ->
        FeaturesGuideScreen(
            state = state,
            onBack = { nav.featuresGuideOpen = false },
            onShowMe = { target ->
                core.resetPairing()
                nav.pairing = false
                nav.featuresGuideOpen = false
                nav.showTarget(target)
            },
            onOpenWalkthrough = {
                core.resetPairing()
                nav.pairing = false
                nav.featuresGuideOpen = false
                preferences.updateWalkthrough { it.goToStep(WalkthroughStep.Welcome) }
                nav.manualWalkthroughOpen = true
            },
            onPairNew = {
                nav.featuresGuideOpen = false
                nav.pairing = true
            },
            onAccessChanged = core::refreshNotificationAccess,
            // Not the bottom: the page scrolls on behind the system's bar.
            modifier = Modifier
                .fillMaxSize()
                .padding(top = padding.calculateTopPadding())
                .consumeWindowInsets(WindowInsets.statusBars),
        )
    }
}

@Composable
internal fun ReportRoute(core: Core, state: CoreState, nav: AppNav, snackbar: SnackbarHostState) {
    Scaffold(snackbarHost = { NectarSnackbarHost(snackbar) }) { padding ->
        app.nectarlink.android.ui.settings.ReportScreen(
            state = state,
            onAsk = core::reportAsk,
            reportLogs = core.reportLogs,
            onBack = { nav.reportOpen = false },
            onYourReports = { nav.yourReports = "" },
            modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding),
        )
    }
}

@Composable
internal fun YourReportsRoute(focus: String, nav: AppNav, snackbar: SnackbarHostState) {
    Scaffold(snackbarHost = { NectarSnackbarHost(snackbar) }) { padding ->
        app.nectarlink.android.ui.settings.YourReportsScreen(
            focusRid = focus.ifEmpty { null },
            onBack = { nav.yourReports = null },
            modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding),
        )
    }
}

@Composable
internal fun PairingRoute(core: Core, state: CoreState, nav: AppNav, pairingActions: PairingActions) {
    if (askingForNetwork(core::refreshNotificationAccess)) {
        NetworkReasonPage()
    } else {
        PairingScreen(state, pairingActions, cancellable = nav.pairing || state.devices.isNotEmpty()) { nav.pairing = false }
    }
}

@Composable
internal fun ChatRoute(device: Device, core: Core, nav: AppNav, snackbar: SnackbarHostState) {
    Scaffold(
        snackbarHost = { NectarSnackbarHost(snackbar) },
    ) { padding ->
        // Dropped from another app: goes to this device, like a share to it (#1237).
        DropToSend(
            pcId = device.id,
            targetName = device.name,
            enabled = true,
            // Not the bottom: the composer's colour goes down to the screen's edge.
            modifier = Modifier
                .fillMaxSize()
                .padding(top = padding.calculateTopPadding())
                .consumeWindowInsets(WindowInsets.statusBars)
                .windowInsetsPadding(ScaffoldDefaults.contentWindowInsets.only(WindowInsetsSides.Horizontal))
                .imePadding(),
        ) {
            app.nectarlink.android.ui.chat.ChatScreen(
                device = device,
                core = core,
                onBack = { nav.chatDeviceId = null },
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

/** Everything that moved between the devices. */
@Composable
internal fun TimelineRoute(core: Core, state: CoreState, nav: AppNav, snackbar: SnackbarHostState) {
    Scaffold(snackbarHost = { NectarSnackbarHost(snackbar) }) { padding ->
        app.nectarlink.android.ui.history.TimelineScreen(
            devices = state.devices,
            source = remember(core) { app.nectarlink.android.ui.history.timelineSource(core) },
            onOpenChat = { nav.chatDeviceId = it },
            onBack = { nav.timelineOpen = false },
            modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding).imePadding(),
        )
    }
}

/** What was copied on the devices. */
@Composable
internal fun ClipboardHistoryRoute(core: Core, state: CoreState, nav: AppNav, snackbar: SnackbarHostState) {
    Scaffold(snackbarHost = { NectarSnackbarHost(snackbar) }) { padding ->
        app.nectarlink.android.ui.history.ClipboardHistoryScreen(
            entries = state.clipboardHistory,
            actions = remember(core) { app.nectarlink.android.ui.history.clipboardHistoryActions(core) },
            onBack = { nav.clipboardOpen = false },
            modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding).imePadding(),
        )
    }
}

@Composable
internal fun WebcamRoute(device: Device, core: Core, nav: AppNav, snackbar: SnackbarHostState) {
    // As Remote: the screen keeps clear of the bars itself, so the PC's webcam
    // in full screen can go under them.
    Scaffold(
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        snackbarHost = { NectarSnackbarHost(snackbar) },
    ) { padding ->
        WebcamScreen(
            device = device,
            core = core,
            autoStart = nav.webcamAutoStart,
            initialHeight = nav.webcamInitialHeight,
            initialCamera = nav.webcamInitialCamera,
            onAutoStartConsumed = {
                nav.webcamAutoStart = false
                nav.webcamInitialHeight = null
                nav.webcamInitialCamera = null
            },
            onAccessChanged = core::refreshNotificationAccess,
            onBack = { nav.webcamPcId = null },
            modifier = Modifier.fillMaxSize().padding(padding),
        )
    }
}

@Composable
internal fun RecorderRoute(device: Device, core: Core, state: CoreState, nav: AppNav, snackbar: SnackbarHostState) {
    Scaffold(
        snackbarHost = { NectarSnackbarHost(snackbar) },
    ) { padding ->
        RecorderScreen(
            device = device,
            state = state,
            core = core,
            snackbar = snackbar,
            onBack = { nav.recordPcId = null },
            modifier = Modifier.fillMaxSize().padding(padding),
        )
    }
}

@Composable
internal fun DeckRoute(
    device: Device,
    core: Core,
    nav: AppNav,
    preferences: Preferences,
    snackbar: SnackbarHostState,
) {
    val sensitivity by preferences.touchpadSensitivity.collectAsStateWithLifecycle()
    Scaffold(
        snackbarHost = { NectarSnackbarHost(snackbar) },
    ) { padding ->
        DeckScreen(
            device = device,
            core = core,
            touchpadSensitivity = sensitivity,
            onBack = { nav.deckPcId = null },
            // Not the bottom: the tiles scroll on behind the system's bar.
            modifier = Modifier
                .fillMaxSize()
                .padding(top = padding.calculateTopPadding())
                .windowInsetsPadding(ScaffoldDefaults.contentWindowInsets.only(WindowInsetsSides.Horizontal)),
            bottomInset = padding.calculateBottomPadding(),
        )
    }
}

/**
 * The Desk clock. Full-screen Screen mirror and Gamepad open over it, so Back returns to it (#1356).
 * [settled] is true once its slide-in has finished.
 */
@Composable
internal fun DeskRoute(
    device: Device,
    core: Core,
    nav: AppNav,
    appearance: Appearance,
    preferences: Preferences,
    session: DeskSession,
    settled: Boolean,
    slideKeyTick: Int,
) {
    val sensitivity by preferences.touchpadSensitivity.collectAsStateWithLifecycle()
    val screenResolution by preferences.screenResolution.collectAsStateWithLifecycle()
    val screenFrameRate by preferences.screenFrameRate.collectAsStateWithLifecycle()
    CoversBackdrop(settled)
    app.nectarlink.android.ui.desk.DeskScreen(
        device = device,
        core = core,
        appearance = appearance,
        session = session,
        settled = settled,
        touchpadSensitivity = sensitivity,
        defaultScreenResolution = screenResolution,
        defaultScreenFrameRate = screenFrameRate,
        slideKeyTick = slideKeyTick,
        onBack = { nav.deskPcId = null },
        onOpenRemote = { mode ->
            nav.remoteInitialGamepad = false
            nav.remoteInitialMode = mode
            nav.remotePcId = device.id
        },
        onOpenGamepad = {
            nav.remoteInitialGamepad = true
            nav.remoteInitialMode = RemoteMode.Touchpad
            nav.remotePcId = device.id
        },
        onVolumeKeysChange = { turnSlides -> nav.deskPresentingPcId = device.id.takeIf { turnSlides } },
        modifier = Modifier.fillMaxSize(),
    )
}

/** A PC's remote: touchpad, keyboard, screen mirror or gamepad. */
@Composable
internal fun RemoteRoute(
    device: Device,
    core: Core,
    nav: AppNav,
    preferences: Preferences,
    snackbar: SnackbarHostState,
) {
    val closeRemote = {
        nav.remoteInitialGamepad = false
        nav.remotePcId = null
    }
    val sensitivity by preferences.touchpadSensitivity.collectAsStateWithLifecycle()
    val screenResolution by preferences.screenResolution.collectAsStateWithLifecycle()
    val screenFrameRate by preferences.screenFrameRate.collectAsStateWithLifecycle()
    Scaffold(
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        snackbarHost = { NectarSnackbarHost(snackbar) },
    ) { padding ->
        app.nectarlink.android.ui.remote.RemoteScreen(
            device = device,
            core = core,
            sensitivity = sensitivity,
            initialMode = nav.remoteInitialMode,
            initialGamepad = nav.remoteInitialGamepad,
            defaultResolution = screenResolution,
            defaultFrameRate = screenFrameRate,
            onBack = closeRemote,
            onVolumeKeysChange = { turnSlides -> nav.presentingPcId = device.id.takeIf { turnSlides } },
            modifier = Modifier.fillMaxSize().padding(padding),
        )
    }
}
