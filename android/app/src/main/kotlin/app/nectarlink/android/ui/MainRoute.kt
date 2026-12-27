// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.ui.home.homePageColor
import app.nectarlink.android.ui.kit.NectarSnackbarHost
import app.nectarlink.android.ui.settings.SettingsScreen
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.android.ui.theme.glassBackdropSource
import app.nectarlink.android.ui.walkthrough.WalkthroughStep
import kotlinx.coroutines.launch

/** Wide or low enough for the tabs to sit at the side ([SideRail]) instead of under the page. */
internal fun tabsAtSide(width: Dp, height: Dp): Boolean = width >= 600.dp || height < 480.dp

/** The two tabs, Home and Settings, over the floating dock or beside the rail. */
@Composable
internal fun MainRoute(
    core: Core,
    state: CoreState,
    nav: AppNav,
    appearance: Appearance,
    preferences: Preferences,
    snackbar: SnackbarHostState,
    showWhatsNewGuideBanner: Boolean,
    crash: CrashCardState,
    starAskedNow: Boolean,
    onQuitApp: () -> Unit,
) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val atSide = tabsAtSide(maxWidth, maxHeight)
    val reducedMotion = LocalReducedMotion.current
    val isGlass = appearance.theme == "glass"
    val glassBackdrop = app.nectarlink.android.ui.theme.rememberGlassBackdrop()
    val onlineCount by remember(state.devices) {
        androidx.compose.runtime.derivedStateOf { state.devices.count { it.online } }
    }
    val pairedCount = state.devices.size
    var homeEditing by remember { mutableStateOf(false) }
    val dockShown = !atSide && !(nav.tab == Tab.Home && homeEditing) && !(nav.tab == Tab.Settings && nav.settingsDeep)
    val undoSnackbarScope = rememberCoroutineScope()
    val showUndoSnackbar: (String, String, () -> Unit) -> Unit = remember(snackbar, undoSnackbarScope) {
        { message, actionLabel, onUndo ->
            undoSnackbarScope.launch {
                snackbar.currentSnackbarData?.dismiss()
                val res = snackbar.showSnackbar(
                    message = message,
                    actionLabel = actionLabel,
                    duration = androidx.compose.material3.SnackbarDuration.Short,
                )
                if (res == androidx.compose.material3.SnackbarResult.ActionPerformed) {
                    onUndo()
                }
            }
        }
    }
    val selectTab: (Tab) -> Unit = { picked ->
        if (picked == Tab.Settings && nav.tab == Tab.Settings) nav.settingsReselect++ else nav.tab = picked
    }
    // Home's page can have a tone of its own (HomeLook): it comes and goes with the tab.
    val sharedPage = MaterialTheme.colorScheme.background
    val homePage = homePageColor()
    val page by animateColorAsState(
        targetValue = if (nav.tab == Tab.Home) homePage else sharedPage,
        animationSpec = Motion.orSnap(reducedMotion, Motion.fade()),
        label = "main_page",
    )
    Row(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
        if (atSide) {
            SideRail(
                selectedTab = nav.tab,
                onSelectTab = selectTab,
                onlineCount = onlineCount,
                pairedCount = pairedCount,
                reducedMotion = reducedMotion,
            )
        }
        Scaffold(
            modifier = Modifier.weight(1f),
            // Where Home's is the same, the window's own background stays in sight.
            containerColor = if (homePage == sharedPage) androidx.compose.ui.graphics.Color.Transparent else page,
            snackbarHost = { NectarSnackbarHost(snackbar) },
            bottomBar = {
                androidx.compose.animation.AnimatedVisibility(
                    visible = dockShown,
                    enter = if (reducedMotion) {
                        EnterTransition.None
                    } else {
                        fadeIn(Motion.fade()) + androidx.compose.animation.slideInVertically(Motion.standard()) { it }
                    },
                    exit = if (reducedMotion) {
                        ExitTransition.None
                    } else {
                        fadeOut(Motion.fade(Motion.FAST)) + androidx.compose.animation.slideOutVertically(Motion.standard()) { it }
                    },
                ) {
                    FloatingBottomPillDock(
                        selectedTab = nav.tab,
                        onSelectTab = selectTab,
                        onlineCount = onlineCount,
                        pairedCount = pairedCount,
                        isGlass = isGlass,
                        reducedMotion = reducedMotion,
                        backdrop = glassBackdrop,
                    )
                }
            },
        ) { padding ->
            val saveableStateHolder = androidx.compose.runtime.saveable.rememberSaveableStateHolder()

            // The pages scroll on behind the dock, and leave room for it at their end (bottomInset).
            // Settings' pages move over each other from the top of the screen, so they leave the
            // status bar's room themselves too.
            val topInset = padding.calculateTopPadding()
            // Tabs slide toward the side of the tab you picked, on a soft spring.
            AnimatedContent(
                targetState = nav.tab,
                transitionSpec = {
                    if (reducedMotion) {
                        EnterTransition.None togetherWith ExitTransition.None
                    } else {
                        val forward = targetState.ordinal > initialState.ordinal
                        val slide = Motion.gentle<androidx.compose.ui.unit.IntOffset>()
                        (
                            slideInHorizontally(slide) { w -> if (forward) w / 6 else -w / 6 } +
                                fadeIn(Motion.fade())
                            ) togetherWith (
                            slideOutHorizontally(slide) { w -> if (forward) -w / 10 else w / 10 } +
                                fadeOut(Motion.fade(Motion.FAST))
                            )
                    }
                },
                modifier = Modifier
                    .fillMaxSize()
                    .glassBackdropSource(glassBackdrop, enabled = isGlass),
                label = "main_tab",
            ) { shownTab ->
                when (shownTab) {
                    Tab.Home -> saveableStateHolder.SaveableStateProvider("tab_home") {
                        Box(Modifier.fillMaxSize().padding(top = topInset)) {
                            HomeRoute(
                                core = core,
                                nav = nav,
                                appearance = appearance,
                                preferences = preferences,
                                snackbar = snackbar,
                                showWhatsNewGuideBanner = showWhatsNewGuideBanner,
                                crash = crash,
                                starAskedNow = starAskedNow,
                                homeEditing = homeEditing,
                                onEditingChange = { homeEditing = it },
                                onShowUndoSnackbar = showUndoSnackbar,
                                bottomInset = padding.calculateBottomPadding(),
                            )
                        }
                    }
                    Tab.Settings -> saveableStateHolder.SaveableStateProvider("tab_settings") {
                        SettingsRoute(
                            core = core,
                            state = state,
                            nav = nav,
                            appearance = appearance,
                            preferences = preferences,
                            onShowUndoSnackbar = showUndoSnackbar,
                            onQuitApp = onQuitApp,
                            topInset = topInset,
                            bottomInset = padding.calculateBottomPadding(),
                        )
                    }
                }
            }
            // Over the page but under a message, which the dock's own fade would wash over.
            if (!isGlass) {
                androidx.compose.animation.AnimatedVisibility(
                    visible = dockShown,
                    enter = if (reducedMotion) EnterTransition.None else fadeIn(Motion.fade()),
                    exit = if (reducedMotion) ExitTransition.None else fadeOut(Motion.fade(Motion.FAST)),
                    modifier = Modifier.fillMaxSize().wrapContentHeight(Alignment.Bottom),
                ) { DockFade(page) }
            }
        }
    }
}

/** The Settings tab. */
@Composable
internal fun SettingsRoute(
    core: Core,
    state: CoreState,
    nav: AppNav,
    appearance: Appearance,
    preferences: Preferences,
    onShowUndoSnackbar: (String, String, () -> Unit) -> Unit,
    onQuitApp: () -> Unit,
    /** How much of the top the status bar covers. */
    topInset: Dp,
    /** How much of the bottom the dock (or the system's bar) covers. */
    bottomInset: Dp,
) {
    val context = LocalContext.current
    val touchpadSensitivity by preferences.touchpadSensitivity.collectAsStateWithLifecycle()
    val screenResolution by preferences.screenResolution.collectAsStateWithLifecycle()
    val screenFrameRate by preferences.screenFrameRate.collectAsStateWithLifecycle()
    val suggestClipboardActions by preferences.suggestClipboardActions.collectAsStateWithLifecycle()
    val pcMediaNotification by preferences.pcMediaNotification.collectAsStateWithLifecycle()
    val volumeKeysControlPc by preferences.volumeKeysControlPc.collectAsStateWithLifecycle()
    val pauseMediaOnPcSoundStop by preferences.pauseMediaOnPcSoundStop.collectAsStateWithLifecycle()
    val pcSoundBufferMs by preferences.pcSoundBufferMs.collectAsStateWithLifecycle()
    val quietWhileUsingPc by preferences.quietWhileUsingPc.collectAsStateWithLifecycle()
    val hideFromRecents by preferences.hideFromRecents.collectAsStateWithLifecycle()
    val backgroundServiceEnabled by preferences.backgroundServiceEnabled.collectAsStateWithLifecycle()
    val startWithoutAsking by app.nectarlink.android.service.PcAutoStart.pcs(context).collectAsStateWithLifecycle()
    val resetAllMessage = stringResource(R.string.settings_reset_home_all_snackbar)
    val homeUndoLabel = stringResource(R.string.home_undo)
    val knownDeviceKinds = remember(state.devices) {
        state.devices.map { dev ->
            dev.id to if (dev.isAndroid) {
                app.nectarlink.android.ui.home.HomeDeviceKind.PEER
            } else {
                app.nectarlink.android.ui.home.HomeDeviceKind.PC
            }
        }
    }
    // Home's layout says whether the card shows: hiding it there and here is the same thing.
    val nowPlayingShown = remember(context, knownDeviceKinds) {
        app.nectarlink.android.ui.home.HomeLayoutStore.nowPlayingShown(context, knownDeviceKinds)
    }
    val showNowPlaying by nowPlayingShown.collectAsStateWithLifecycle(initialValue = remember(nowPlayingShown) {
        app.nectarlink.android.ui.home.HomeLayoutStore.isNowPlayingShown(context, knownDeviceKinds)
    })
    SettingsScreen(
        state = state,
        appearance = appearance,
        onAppearance = preferences::update,
        touchpadSensitivity = touchpadSensitivity,
        onTouchpadSensitivity = preferences::updateTouchpadSensitivity,
        screenResolution = screenResolution,
        onScreenResolution = preferences::updateScreenResolution,
        screenFrameRate = screenFrameRate,
        onScreenFrameRate = preferences::updateScreenFrameRate,
        onUnpair = { id ->
            app.nectarlink.android.ui.home.HomeLayoutStore.removeDevice(context, id)
            core.unpair(id)
        },
        onPairNew = { nav.pairing = true },
        onAccessChanged = core::refreshNotificationAccess,
        updater = (context.applicationContext as NectarlinkApplication).updater,
        onSetStorageEnabled = core::setStorageEnabled,
        onSetMicEnabled = core::setMicEnabled,
        onSetUnlockEnabled = core::setUnlockEnabled,
        onSetClipboardAccepted = core::setClipboardAccepted,
        startWithoutAsking = startWithoutAsking,
        onSetStartWithoutAsking = { pc, on -> app.nectarlink.android.service.PcAutoStart.set(context, pc, on) },
        onAddSafFolder = core::addSafFolder,
        onRemoveSafFolder = core::removeSafFolder,
        onSetReceiveFolder = core::setReceiveFolder,
        onSetClipboardHistoryEnabled = core::setClipboardHistoryEnabled,
        onClearClipboardHistory = core::clearClipboardHistory,
        suggestClipboardActions = suggestClipboardActions,
        onSetSuggestClipboardActions = preferences::updateSuggestClipboardActions,
        showNowPlaying = showNowPlaying,
        onShowNowPlaying = { enabled ->
            app.nectarlink.android.ui.home.HomeLayoutStore.setNowPlayingHidden(
                context = context,
                hidden = !enabled,
                knownDevices = knownDeviceKinds,
            )
        },
        onResetHomeAll = {
            val snap = app.nectarlink.android.ui.home.HomeLayoutStore.resetAll(
                context = context,
                knownDevices = knownDeviceKinds,
            )
            onShowUndoSnackbar(resetAllMessage, homeUndoLabel) {
                app.nectarlink.android.ui.home.HomeLayoutStore.restore(
                    context = context,
                    snapshot = snap,
                    knownDevices = knownDeviceKinds,
                )
            }
        },
        pcMediaNotification = pcMediaNotification,
        onSetPcMediaNotification = preferences::updatePcMediaNotification,
        volumeKeysControlPc = volumeKeysControlPc,
        onSetVolumeKeysControlPc = preferences::updateVolumeKeysControlPc,
        pauseMediaOnPcSoundStop = pauseMediaOnPcSoundStop,
        onSetPauseMediaOnPcSoundStop = preferences::updatePauseMediaOnPcSoundStop,
        pcSoundBufferMs = pcSoundBufferMs,
        onSetPcSoundBufferMs = preferences::updatePcSoundBufferMs,
        quietWhileUsingPc = quietWhileUsingPc,
        onSetQuietWhileUsingPc = preferences::updateQuietWhileUsingPc,
        hideFromRecents = hideFromRecents,
        onSetHideFromRecents = preferences::updateHideFromRecents,
        backgroundServiceEnabled = backgroundServiceEnabled,
        onToggleBackgroundService = { enabled ->
            preferences.updateBackgroundServiceEnabled(enabled)
            if (enabled) {
                core.start()
                ConnectionService.start(context, fromForeground = true)
            } else {
                ConnectionService.stop(context)
            }
        },
        onSetTimelineRetentionDays = core::setTimelineRetentionDays,
        onClearTimeline = core::clearTimeline,
        onClearMessageCache = core::clearMessageCache,
        onClearPhotoCache = core::clearPhotoThumbnailsCache,
        onClearReceivedFileHistory = core::clearReceivedFileHistory,
        onClearEverything = core::clearEverything,
        onToggleLocalSend = core::setLocalSendEnabled,
        onToggleAwayMode = core::setAwayMode,
        onToggleUsbOnly = core::setUsbOnly,
        onToggleBluetoothLink = core::setBluetoothLink,
        onOpenWalkthrough = {
            preferences.updateWalkthrough { it.goToStep(WalkthroughStep.Welcome) }
            nav.manualWalkthroughOpen = true
        },
        onOpenFeaturesGuide = {
            nav.featuresGuideOpen = true
        },
        onReportProblem = { nav.reportOpen = true },
        onYourReports = { nav.yourReports = "" },
        onQuitApp = onQuitApp,
        link = nav.settingsLink,
        onLinkConsumed = { nav.settingsLink = null },
        reselect = nav.settingsReselect,
        onDepthChange = { nav.settingsDeep = it },
        topInset = topInset,
        bottomInset = bottomInset,
        modifier = Modifier.fillMaxSize(),
    )
}
