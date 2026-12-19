// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.ui.settings.SettingsScreen
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.glassBackdropSource
import app.nectarlink.android.ui.walkthrough.WalkthroughStep
import kotlinx.coroutines.launch

/** The two tabs, Home and Settings, under the floating dock. */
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
) = Box(Modifier.fillMaxSize()) {
    val reducedMotion = LocalReducedMotion.current
    val isGlass = appearance.theme == "glass"
    val glassBackdrop = app.nectarlink.android.ui.theme.rememberGlassBackdrop()
    val onlineCount by remember(state.devices) {
        androidx.compose.runtime.derivedStateOf { state.devices.count { it.online } }
    }
    val pairedCount = state.devices.size
    var homeEditing by remember { mutableStateOf(false) }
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
    Scaffold(
        containerColor = androidx.compose.ui.graphics.Color.Transparent,
        snackbarHost = { SnackbarHost(snackbar) },
        bottomBar = {
            androidx.compose.animation.AnimatedVisibility(
                visible = !(nav.tab == Tab.Home && homeEditing) && !(nav.tab == Tab.Settings && nav.settingsDeep),
                enter = if (reducedMotion) {
                    EnterTransition.None
                } else {
                    fadeIn(tween(180)) + androidx.compose.animation.slideInVertically { it }
                },
                exit = if (reducedMotion) {
                    ExitTransition.None
                } else {
                    fadeOut(tween(140)) + androidx.compose.animation.slideOutVertically { it }
                },
            ) {
                FloatingBottomPillDock(
                    selectedTab = nav.tab,
                    onSelectTab = { picked ->
                        if (picked == Tab.Settings && nav.tab == Tab.Settings) nav.settingsReselect++ else nav.tab = picked
                    },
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

        // Only apply top scaffold padding here so LazyColumns in HomeScreen/SettingsScreen
        // (which have bottom = 104.dp contentPadding) glide smoothly behind the floating glass dock.
        // Tabs slide toward the side of the tab you picked, on a soft spring.
        AnimatedContent(
            targetState = nav.tab,
            transitionSpec = {
                if (reducedMotion) {
                    EnterTransition.None togetherWith ExitTransition.None
                } else {
                    val forward = targetState.ordinal > initialState.ordinal
                    val slide = androidx.compose.animation.core.spring<androidx.compose.ui.unit.IntOffset>(
                        dampingRatio = 0.82f,
                        stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow,
                    )
                    (
                        slideInHorizontally(slide) { w -> if (forward) w / 6 else -w / 6 } +
                            fadeIn(tween(220, easing = FastOutSlowInEasing))
                        ) togetherWith (
                        slideOutHorizontally(slide) { w -> if (forward) -w / 10 else w / 10 } +
                            fadeOut(tween(120))
                        )
                }
            },
            modifier = Modifier
                .fillMaxSize()
                .padding(top = padding.calculateTopPadding())
                .glassBackdropSource(glassBackdrop, enabled = isGlass),
            label = "main_tab",
        ) { shownTab ->
            when (shownTab) {
                Tab.Home -> saveableStateHolder.SaveableStateProvider("tab_home") {
                    HomeRoute(
                        core = core,
                        state = state,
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
                Tab.Settings -> saveableStateHolder.SaveableStateProvider("tab_settings") {
                    SettingsRoute(
                        core = core,
                        state = state,
                        nav = nav,
                        appearance = appearance,
                        preferences = preferences,
                        onShowUndoSnackbar = showUndoSnackbar,
                        onQuitApp = onQuitApp,
                    )
                }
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
) {
    val context = LocalContext.current
    val touchpadSensitivity by preferences.touchpadSensitivity.collectAsStateWithLifecycle()
    val screenResolution by preferences.screenResolution.collectAsStateWithLifecycle()
    val screenFrameRate by preferences.screenFrameRate.collectAsStateWithLifecycle()
    val suggestClipboardActions by preferences.suggestClipboardActions.collectAsStateWithLifecycle()
    val showNowPlaying by preferences.showNowPlaying.collectAsStateWithLifecycle()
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
        onSetClipboardHistoryEnabled = core::setClipboardHistoryEnabled,
        onClearClipboardHistory = core::clearClipboardHistory,
        suggestClipboardActions = suggestClipboardActions,
        onSetSuggestClipboardActions = preferences::updateSuggestClipboardActions,
        showNowPlaying = showNowPlaying,
        onShowNowPlaying = { enabled ->
            preferences.updateShowNowPlaying(enabled)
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
            preferences.updateShowNowPlaying(true)
            onShowUndoSnackbar(resetAllMessage, homeUndoLabel) {
                app.nectarlink.android.ui.home.HomeLayoutStore.restore(
                    context = context,
                    snapshot = snap,
                    knownDevices = knownDeviceKinds,
                )
                preferences.updateShowNowPlaying(
                    app.nectarlink.android.ui.home.HomeLayoutStore.isNowPlayingShown(context),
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
        modifier = Modifier.fillMaxSize(),
    )
}
