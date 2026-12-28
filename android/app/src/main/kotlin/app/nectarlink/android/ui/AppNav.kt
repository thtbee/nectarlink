// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.PairingState
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.remote.pages.VolumeButtons
import app.nectarlink.android.ui.settings.SettingsLink
import app.nectarlink.android.ui.settings.settingsLinkFor

/**
 * Where the app is: the tab, the screen over it and what each screen opened with.
 * Each value is its own (saveable) state, so a screen reads only what it shows.
 */
@Stable
internal class AppNav(
    tab: MutableState<Tab>,
    pairing: MutableState<Boolean>,
    manualWalkthroughOpen: MutableState<Boolean>,
    activeFirstRunWalkthrough: MutableState<Boolean>,
    featuresGuideOpen: MutableState<Boolean>,
    reportOpen: MutableState<Boolean>,
    yourReports: MutableState<String?>,
    pendingHighlightTarget: MutableState<GuideHighlightTarget?>,
    settingsLink: MutableState<SettingsLink?>,
    settingsReselect: MutableState<Int>,
    settingsDeep: MutableState<Boolean>,
    remotePcId: MutableState<String?>,
    remoteInitialMode: MutableState<RemoteMode>,
    remoteInitialGamepad: MutableState<Boolean>,
    deckPcId: MutableState<String?>,
    deskPcId: MutableState<String?>,
    volumeButtons: MutableState<VolumeButtons?>,
    deskVolumeButtons: MutableState<VolumeButtons?>,
    recordPcId: MutableState<String?>,
    webcamPcId: MutableState<String?>,
    chatDeviceId: MutableState<String?>,
    timelineOpen: MutableState<Boolean>,
    clipboardOpen: MutableState<Boolean>,
    webcamAutoStart: MutableState<Boolean>,
    webcamInitialHeight: MutableState<Int?>,
    webcamInitialCamera: MutableState<String?>,
) {
    var tab by tab
    var pairing by pairing
    var manualWalkthroughOpen by manualWalkthroughOpen
    var activeFirstRunWalkthrough by activeFirstRunWalkthrough
    var featuresGuideOpen by featuresGuideOpen
    var reportOpen by reportOpen
    /** Your reports, at a report ("" for the list); null while closed. */
    var yourReports by yourReports
    /** Home's guide targets; Settings' go through [settingsLink], which lands on a row. */
    var pendingHighlightTarget by pendingHighlightTarget
    var settingsLink by settingsLink
    /** Taps on the Settings tab while it shows: search from its home, home from deeper. */
    var settingsReselect by settingsReselect
    /** A Settings page covers its home list: the dock steps aside. */
    var settingsDeep by settingsDeep
    var remotePcId by remotePcId
    var remoteInitialMode by remoteInitialMode
    var remoteInitialGamepad by remoteInitialGamepad
    var deckPcId by deckPcId
    var deskPcId by deskPcId
    /**
     * The PC whose slides' controls show, in Control PC and beside the Desk clock. Two, since the
     * one still says it's closing after the other has opened over it.
     */
    var volumeButtons by volumeButtons
    var deskVolumeButtons by deskVolumeButtons
    var recordPcId by recordPcId
    var webcamPcId by webcamPcId
    var chatDeviceId by chatDeviceId
    /** The Timeline's own page, and the clipboard history's. A chat opened from the first lies over it. */
    var timelineOpen by timelineOpen
    var clipboardOpen by clipboardOpen
    var webcamAutoStart by webcamAutoStart
    var webcamInitialHeight by webcamInitialHeight
    var webcamInitialCamera by webcamInitialCamera

    /** Opens a guide's or an ask's place: Home's highlight, or Settings' page and row. */
    fun showTarget(target: GuideHighlightTarget, row: String? = null, pcId: String? = null) {
        tab = tabFor(target)
        if (tab == Tab.Settings) {
            settingsLink = settingsLinkFor(target, row, pcId)
        } else {
            pendingHighlightTarget = target
        }
    }

    /**
     * Closes what's over the tabs, for a place asked for from outside: it must not open under
     * another screen. Not the first run, which has to be finished or skipped first.
     */
    fun clearSubScreens(core: Core) {
        if (pairing) {
            core.resetPairing()
            pairing = false
        }
        manualWalkthroughOpen = false
        featuresGuideOpen = false
        reportOpen = false
        yourReports = null
        timelineOpen = false
        clipboardOpen = false
        remotePcId = null
        deckPcId = null
        deskPcId = null
        recordPcId = null
        webcamPcId = null
        chatDeviceId = null
    }

    /** What's open over the tabs, with the devices that are still paired. */
    private fun place(state: CoreState, showWalkthrough: Boolean): NavPlace = NavPlace(
        walkthrough = showWalkthrough,
        featuresGuide = featuresGuideOpen,
        yourReports = yourReports,
        report = reportOpen,
        pairing = pairing || state.pairing != PairingState.Idle,
        chat = chatDeviceId?.let { state.device(it) }?.id,
        timeline = timelineOpen,
        clipboard = clipboardOpen,
        webcam = webcamPcId?.let { state.device(it) }?.id,
        record = recordPcId?.let { state.device(it) }?.id,
        deck = deckPcId?.let { state.device(it) }?.id,
        remote = remotePcId?.let { state.device(it) }?.id,
        desk = deskPcId?.let { state.device(it) }?.id,
    )

    /** The screen to show over (or instead of) the tabs. */
    fun route(state: CoreState, showWalkthrough: Boolean): ScreenRoute = when {
        state.status is CoreStatus.Starting -> ScreenRoute.Starting
        // Reports are made from files on the phone: they open without the core too.
        state.status is CoreStatus.Failed -> if (reportOpen) ScreenRoute.Report else ScreenRoute.Failed(state.status.message)
        else -> place(state, showWalkthrough).route
    }

    /** The screen Back shows from [shown], or null where Back isn't for the screens to handle. */
    fun below(shown: ScreenRoute, state: CoreState, showWalkthrough: Boolean): ScreenRoute? = when {
        shown is ScreenRoute.Main || shown is ScreenRoute.Starting || shown is ScreenRoute.Failed -> null
        state.status is CoreStatus.Failed -> ScreenRoute.Failed(state.status.message)
        // The first run ends by its own buttons.
        shown is ScreenRoute.Walkthrough && !manualWalkthroughOpen -> null
        // With nothing paired there's nothing to go back to that isn't this.
        shown is ScreenRoute.Pairing && !pairing && state.devices.isEmpty() -> null
        else -> place(state, showWalkthrough).without(shown).route
    }

    /** Closes [shown], as Back does. */
    fun close(shown: ScreenRoute, core: Core) {
        when (shown) {
            ScreenRoute.Walkthrough -> manualWalkthroughOpen = false
            ScreenRoute.FeaturesGuide -> featuresGuideOpen = false
            is ScreenRoute.YourReports -> yourReports = null
            ScreenRoute.Report -> reportOpen = false
            ScreenRoute.Pairing -> {
                core.resetPairing()
                pairing = false
            }
            is ScreenRoute.Chat -> chatDeviceId = null
            ScreenRoute.Timeline -> timelineOpen = false
            ScreenRoute.ClipboardHistory -> clipboardOpen = false
            is ScreenRoute.Webcam -> webcamPcId = null
            is ScreenRoute.Recorder -> recordPcId = null
            is ScreenRoute.Deck -> deckPcId = null
            is ScreenRoute.Remote -> {
                remoteInitialGamepad = false
                remotePcId = null
            }
            is ScreenRoute.Desk -> deskPcId = null
            ScreenRoute.Starting, is ScreenRoute.Failed, ScreenRoute.Main -> Unit
        }
    }
}

@Composable
internal fun rememberAppNav(): AppNav {
    val tab = rememberSaveable { mutableStateOf(Tab.Home) }
    val pairing = rememberSaveable { mutableStateOf(false) }
    val manualWalkthroughOpen = rememberSaveable { mutableStateOf(false) }
    val activeFirstRunWalkthrough = rememberSaveable { mutableStateOf(false) }
    val featuresGuideOpen = rememberSaveable { mutableStateOf(false) }
    val reportOpen = rememberSaveable { mutableStateOf(false) }
    val yourReports = rememberSaveable { mutableStateOf<String?>(null) }
    val pendingHighlightTarget = rememberSaveable { mutableStateOf<GuideHighlightTarget?>(null) }
    val settingsLink = remember { mutableStateOf<SettingsLink?>(null) }
    val settingsReselect = remember { mutableIntStateOf(0) }
    val settingsDeep = remember { mutableStateOf(false) }
    val remotePcId = rememberSaveable { mutableStateOf<String?>(null) }
    val remoteInitialMode = rememberSaveable { mutableStateOf(RemoteMode.Touchpad) }
    val remoteInitialGamepad = rememberSaveable { mutableStateOf(false) }
    val deckPcId = rememberSaveable { mutableStateOf<String?>(null) }
    val deskPcId = rememberSaveable { mutableStateOf<String?>(null) }
    val volumeButtons = remember { mutableStateOf<VolumeButtons?>(null) }
    val deskVolumeButtons = remember { mutableStateOf<VolumeButtons?>(null) }
    val recordPcId = rememberSaveable { mutableStateOf<String?>(null) }
    val webcamPcId = rememberSaveable { mutableStateOf<String?>(null) }
    val chatDeviceId = rememberSaveable { mutableStateOf<String?>(null) }
    val timelineOpen = rememberSaveable { mutableStateOf(false) }
    val clipboardOpen = rememberSaveable { mutableStateOf(false) }
    val webcamAutoStart = rememberSaveable { mutableStateOf(false) }
    val webcamInitialHeight = rememberSaveable { mutableStateOf<Int?>(null) }
    val webcamInitialCamera = rememberSaveable { mutableStateOf<String?>(null) }
    return remember {
        AppNav(
            tab = tab,
            pairing = pairing,
            manualWalkthroughOpen = manualWalkthroughOpen,
            activeFirstRunWalkthrough = activeFirstRunWalkthrough,
            featuresGuideOpen = featuresGuideOpen,
            reportOpen = reportOpen,
            yourReports = yourReports,
            pendingHighlightTarget = pendingHighlightTarget,
            settingsLink = settingsLink,
            settingsReselect = settingsReselect,
            settingsDeep = settingsDeep,
            remotePcId = remotePcId,
            remoteInitialMode = remoteInitialMode,
            remoteInitialGamepad = remoteInitialGamepad,
            deckPcId = deckPcId,
            deskPcId = deskPcId,
            volumeButtons = volumeButtons,
            deskVolumeButtons = deskVolumeButtons,
            recordPcId = recordPcId,
            webcamPcId = webcamPcId,
            chatDeviceId = chatDeviceId,
            timelineOpen = timelineOpen,
            clipboardOpen = clipboardOpen,
            webcamAutoStart = webcamAutoStart,
            webcamInitialHeight = webcamInitialHeight,
            webcamInitialCamera = webcamInitialCamera,
        )
    }
}
