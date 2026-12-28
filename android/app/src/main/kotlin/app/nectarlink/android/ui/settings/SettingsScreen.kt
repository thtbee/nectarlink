// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.net.Uri
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.ui.kit.BackContent
import app.nectarlink.android.ui.kit.ConfirmDialog
import app.nectarlink.android.ui.kit.Covered
import app.nectarlink.android.ui.kit.LocalOnShow
import app.nectarlink.android.ui.kit.PageMove
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.proximity.anyOn
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.StoreCapabilities
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.ui.AppLanguage
import app.nectarlink.android.ui.kit.segmentShape
import app.nectarlink.android.ui.rememberScreenFrameRates
import app.nectarlink.android.ui.shownNames
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.update.AppUpdater
import app.nectarlink.services.client.NectarlinkServiceContract
import kotlinx.coroutines.delay

/**
 * What every page of Settings reads and changes, gathered once by [SettingsScreen]: the
 * phone's state, the app's settings with their setters, and how to move between pages.
 */
internal class SettingsEnv(
    val state: CoreState,
    val appearance: Appearance,
    val onAppearance: ((Appearance) -> Appearance) -> Unit,
    val touchpadSensitivity: Float,
    val onTouchpadSensitivity: (Float) -> Unit,
    val screenResolution: Int,
    val onScreenResolution: (Int) -> Unit,
    val screenFrameRate: Int,
    val onScreenFrameRate: (Int) -> Unit,
    val onAccessChanged: () -> Unit,
    val updater: AppUpdater,
    val onSetStorageEnabled: (String, Boolean) -> Unit,
    val onSetMicEnabled: (String, Boolean) -> Unit,
    val onSetUnlockEnabled: (String, Boolean) -> Unit,
    val onSetClipboardAccepted: (String, Boolean) -> Unit,
    val startWithoutAsking: Set<String>,
    val onSetStartWithoutAsking: (String, Boolean) -> Unit,
    val onAddSafFolder: (Uri) -> Unit,
    val onRemoveSafFolder: (String) -> Unit,
    val onSetReceiveFolder: (Uri?) -> Unit,
    val onSetClipboardHistoryEnabled: (Boolean) -> Unit,
    val onClearClipboardHistory: () -> Unit,
    val suggestClipboardActions: Boolean,
    val onSetSuggestClipboardActions: (Boolean) -> Unit,
    val showNowPlaying: Boolean,
    val onShowNowPlaying: (Boolean) -> Unit,
    val onResetHomeAll: () -> Unit,
    val pcMediaNotification: Boolean,
    val onSetPcMediaNotification: (Boolean) -> Unit,
    val volumeKeysControlPc: Boolean,
    val onSetVolumeKeysControlPc: (Boolean) -> Unit,
    val pauseMediaOnPcSoundStop: Boolean,
    val onSetPauseMediaOnPcSoundStop: (Boolean) -> Unit,
    val pcSoundBufferMs: Int,
    val onSetPcSoundBufferMs: (Int) -> Unit,
    val quietWhileUsingPc: Boolean,
    val onSetQuietWhileUsingPc: (Boolean) -> Unit,
    val hideFromRecents: Boolean,
    val onSetHideFromRecents: (Boolean) -> Unit,
    val backgroundServiceEnabled: Boolean,
    val onToggleBackgroundService: (Boolean) -> Unit,
    val onSetTimelineRetentionDays: (UInt) -> Unit,
    val onClearTimeline: () -> Unit,
    val onClearMessageCache: () -> Unit,
    val onClearPhotoCache: () -> Unit,
    val onClearReceivedFileHistory: () -> Unit,
    val onToggleLocalSend: (Boolean) -> Unit,
    val onToggleAwayMode: (Boolean) -> Unit,
    val onToggleUsbOnly: (Boolean) -> Unit,
    val onToggleBluetoothLink: (Boolean) -> Unit,
    val onOpenWalkthrough: () -> Unit,
    val onOpenFeaturesGuide: () -> Unit,
    val onReportProblem: () -> Unit,
    val onYourReports: () -> Unit,
    val permissions: PermissionRequests,
    /** Whether the Elevated helper runs, or the system add-on covers it. */
    val elevatedRunning: Boolean,
    val rowContext: RowContext,
    val bottomPadding: Dp,
    /** Opens a page above this one. */
    val go: (SettingsPage) -> Unit,
    /** Opens a page and lands on one of its rows. */
    val land: (SettingsLink) -> Unit,
    val askUnpair: (Device) -> Unit,
    val askClearEverything: () -> Unit,
    val askQuit: () -> Unit,
) {
    /** Power and permissions at its power level: where every "Needs Elevated" goes. */
    fun setUpPower() = land(SettingsLink(SettingsPage.Section(SettingsSection.POWER), SettingRow.POWER_LEVEL.key))

    val assistOn: Boolean
        get() = state.inputAccess || state.hasElevatedCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION)
}

/** Wider than this, Settings shows its list and a page side by side. */
internal val TWO_PANE_WIDTH = 840.dp

/** The list's width beside a page on a wide screen. */
private val LIST_PANE_WIDTH = 380.dp

/**
 * Settings: a short home list (what needs you, your devices, this phone's sections and
 * the app's), each row opening a short page. Search lands on the row itself. On a wide
 * screen the list stays on the left and the page shows on the right.
 *
 * [link] opens a place from elsewhere: a guide's "Show me", a PC's ask, a notification.
 * [reselect] counts taps on the Settings tab while it shows: from the home list one opens
 * search, from deeper it goes home. [onDepthChange] says when a page covers the home list,
 * so the dock can step aside.
 */
@Composable
internal fun SettingsScreen(
    state: CoreState,
    appearance: Appearance,
    onAppearance: ((Appearance) -> Appearance) -> Unit,
    touchpadSensitivity: Float,
    onTouchpadSensitivity: (Float) -> Unit,
    screenResolution: Int,
    onScreenResolution: (Int) -> Unit,
    screenFrameRate: Int,
    onScreenFrameRate: (Int) -> Unit,
    onUnpair: (String) -> Unit,
    onPairNew: () -> Unit,
    onAccessChanged: () -> Unit,
    updater: AppUpdater,
    onSetStorageEnabled: (pcId: String, enabled: Boolean) -> Unit = { _, _ -> },
    onSetMicEnabled: (pcId: String, enabled: Boolean) -> Unit = { _, _ -> },
    onSetUnlockEnabled: (pcId: String, enabled: Boolean) -> Unit = { _, _ -> },
    onSetClipboardAccepted: (deviceId: String, on: Boolean) -> Unit = { _, _ -> },
    startWithoutAsking: Set<String> = emptySet(),
    onSetStartWithoutAsking: (pcId: String, on: Boolean) -> Unit = { _, _ -> },
    onAddSafFolder: (Uri) -> Unit = {},
    onRemoveSafFolder: (String) -> Unit = {},
    onSetReceiveFolder: (Uri?) -> Unit = {},
    onSetClipboardHistoryEnabled: (Boolean) -> Unit = {},
    onClearClipboardHistory: () -> Unit = {},
    suggestClipboardActions: Boolean = true,
    onSetSuggestClipboardActions: (Boolean) -> Unit = {},
    showNowPlaying: Boolean,
    onShowNowPlaying: (Boolean) -> Unit,
    onResetHomeAll: () -> Unit = {},
    pcMediaNotification: Boolean = true,
    onSetPcMediaNotification: (Boolean) -> Unit = {},
    volumeKeysControlPc: Boolean = true,
    onSetVolumeKeysControlPc: (Boolean) -> Unit = {},
    pauseMediaOnPcSoundStop: Boolean = true,
    onSetPauseMediaOnPcSoundStop: (Boolean) -> Unit = {},
    pcSoundBufferMs: Int = 40,
    onSetPcSoundBufferMs: (Int) -> Unit = {},
    quietWhileUsingPc: Boolean = false,
    onSetQuietWhileUsingPc: (Boolean) -> Unit = {},
    hideFromRecents: Boolean = false,
    onSetHideFromRecents: (Boolean) -> Unit = {},
    backgroundServiceEnabled: Boolean = true,
    onToggleBackgroundService: (Boolean) -> Unit = {},
    onSetTimelineRetentionDays: (UInt) -> Unit = {},
    onClearTimeline: () -> Unit = {},
    onClearMessageCache: () -> Unit = {},
    onClearPhotoCache: () -> Unit = {},
    onClearReceivedFileHistory: () -> Unit = {},
    onClearEverything: () -> Unit = {},
    onToggleLocalSend: (Boolean) -> Unit = {},
    onToggleAwayMode: (Boolean) -> Unit = {},
    onToggleUsbOnly: (Boolean) -> Unit = {},
    onToggleBluetoothLink: (Boolean) -> Unit = {},
    onOpenWalkthrough: () -> Unit = {},
    onOpenFeaturesGuide: () -> Unit = {},
    onReportProblem: () -> Unit = {},
    onYourReports: () -> Unit = {},
    onQuitApp: () -> Unit = {},
    link: SettingsLink? = null,
    onLinkConsumed: () -> Unit = {},
    reselect: Int = 0,
    onDepthChange: (Boolean) -> Unit = {},
    /** How much of the top the status bar covers: every page leaves its own room for it, and moves with it. */
    topInset: Dp = 0.dp,
    /** How much of the bottom the dock (or the system's bar) covers. */
    bottomInset: Dp = 80.dp,
    modifier: Modifier = Modifier,
) {
    val nav = rememberSettingsNav()
    var confirmUnpair by remember { mutableStateOf<Device?>(null) }
    var confirmClearEverything by remember { mutableStateOf(false) }
    var confirmQuit by remember { mutableStateOf(false) }
    var renaming by rememberSaveable { mutableStateOf(false) }
    var renamed by remember { mutableIntStateOf(0) }
    val permissions = rememberPermissionRequests()
    val elevatedState by Elevated.state.collectAsStateWithLifecycle()
    val elevatedRunning = state.elevated || state.hideElevated
    val rowContext = rememberRowContext(state)
    val context = LocalContext.current
    val asked by remember(context) { app.nectarlink.android.notifications.PermissionAsks.asked(context) }.collectAsStateWithLifecycle()

    // Showing Settings reads every access again (the app's resume does too): one changed
    // in Android's own settings never shows stale here.
    RefreshAccessOnShow(onAccessChanged)

    LaunchedEffect(link) {
        val open = link ?: return@LaunchedEffect
        nav.open(open)
        onLinkConsumed()
    }
    // A device unpaired elsewhere takes its pages with it.
    LaunchedEffect(nav.top, state.devices, state.status) {
        val gone = when (val top = nav.top) {
            is SettingsPage.Device -> state.device(top.id) == null
            is SettingsPage.Sub -> top.deviceId != null && state.device(top.deviceId) == null
            else -> false
        }
        if (gone && state.status is CoreStatus.Ready) nav.home()
    }

    // Android connects the listener a moment after the app starts: allowed is allowed. Asked every
    // time, not behind `||`: a composable that's skipped shifts what's remembered after it.
    val listenerComing = rememberListenerComing(state.notificationAccess)
    val needsInputs = NeedsInputs(
        notificationAccess = state.notificationAccess || listenerComing,
        backgroundUnrestricted = state.backgroundUnrestricted,
        smsAccess = state.smsAccess,
        callAccess = state.callAccess,
        contactsAccess = state.contactsAccess,
        photoAccess = state.photoAccess,
        elevatedStopped = !state.hideElevated && !state.elevated && Elevated.isSetUp() &&
            (elevatedState is Elevated.State.Failed || elevatedState == Elevated.State.Waiting),
        // Texts, calls, contacts and photos once a paired PC asked for them.
        wanted = wantedFor(
            app.nectarlink.android.notifications.PermissionAsks.wantedBy(asked, state.devices.mapTo(mutableSetOf()) { it.id }),
        ),
    )
    val needs = needsYou(needsInputs)
    val off = everythingOff(needsInputs).size

    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val reduced = LocalReducedMotion.current
    val heroHeight = heroHeightFor(LocalConfiguration.current.screenHeightDp, LocalDensity.current.fontScale)
    BoxWithConstraints(modifier.fillMaxSize()) {
        val twoPane = maxWidth >= TWO_PANE_WIDTH
        LaunchedEffect(reselect) {
            if (reselect != 0) nav.reselect(twoPane)
        }
        // On a wide screen a page always shows beside the list.
        LaunchedEffect(twoPane, nav.atHome) {
            if (twoPane && nav.atHome) nav.showBeside(SettingsPage.Section(SettingsSection.POWER))
        }
        val deep = !twoPane && !nav.atHome
        LaunchedEffect(deep) { onDepthChange(deep) }
        val env = SettingsEnv(
            state = state,
            appearance = appearance,
            onAppearance = onAppearance,
            touchpadSensitivity = touchpadSensitivity,
            onTouchpadSensitivity = onTouchpadSensitivity,
            screenResolution = screenResolution,
            onScreenResolution = onScreenResolution,
            screenFrameRate = rememberScreenFrameRates().effective(screenFrameRate),
            onScreenFrameRate = onScreenFrameRate,
            onAccessChanged = onAccessChanged,
            updater = updater,
            onSetStorageEnabled = onSetStorageEnabled,
            onSetMicEnabled = onSetMicEnabled,
            onSetUnlockEnabled = onSetUnlockEnabled,
            onSetClipboardAccepted = onSetClipboardAccepted,
            startWithoutAsking = startWithoutAsking,
            onSetStartWithoutAsking = onSetStartWithoutAsking,
            onAddSafFolder = onAddSafFolder,
            onRemoveSafFolder = onRemoveSafFolder,
            onSetReceiveFolder = onSetReceiveFolder,
            onSetClipboardHistoryEnabled = onSetClipboardHistoryEnabled,
            onClearClipboardHistory = onClearClipboardHistory,
            suggestClipboardActions = suggestClipboardActions,
            onSetSuggestClipboardActions = onSetSuggestClipboardActions,
            showNowPlaying = showNowPlaying,
            onShowNowPlaying = onShowNowPlaying,
            onResetHomeAll = onResetHomeAll,
            pcMediaNotification = pcMediaNotification,
            onSetPcMediaNotification = onSetPcMediaNotification,
            volumeKeysControlPc = volumeKeysControlPc,
            onSetVolumeKeysControlPc = onSetVolumeKeysControlPc,
            pauseMediaOnPcSoundStop = pauseMediaOnPcSoundStop,
            onSetPauseMediaOnPcSoundStop = onSetPauseMediaOnPcSoundStop,
            pcSoundBufferMs = pcSoundBufferMs,
            onSetPcSoundBufferMs = onSetPcSoundBufferMs,
            quietWhileUsingPc = quietWhileUsingPc,
            onSetQuietWhileUsingPc = onSetQuietWhileUsingPc,
            hideFromRecents = hideFromRecents,
            onSetHideFromRecents = onSetHideFromRecents,
            backgroundServiceEnabled = backgroundServiceEnabled,
            onToggleBackgroundService = onToggleBackgroundService,
            onSetTimelineRetentionDays = onSetTimelineRetentionDays,
            onClearTimeline = onClearTimeline,
            onClearMessageCache = onClearMessageCache,
            onClearPhotoCache = onClearPhotoCache,
            onClearReceivedFileHistory = onClearReceivedFileHistory,
            onToggleLocalSend = onToggleLocalSend,
            onToggleAwayMode = onToggleAwayMode,
            onToggleUsbOnly = onToggleUsbOnly,
            onToggleBluetoothLink = onToggleBluetoothLink,
            onOpenWalkthrough = onOpenWalkthrough,
            onOpenFeaturesGuide = onOpenFeaturesGuide,
            onReportProblem = onReportProblem,
            onYourReports = onYourReports,
            permissions = permissions,
            elevatedRunning = elevatedRunning,
            rowContext = rowContext,
            // Pages over the home list have no dock under them; beside it, they do.
            bottomPadding = if (twoPane) bottomInset + 24.dp else navBottom + 32.dp,
            go = { page -> nav.push(page) },
            land = nav::open,
            askUnpair = { confirmUnpair = it },
            askClearEverything = { confirmClearEverything = true },
            askQuit = { confirmQuit = true },
        )
        val homeModel = settingsHomeModel(env, needs, off, renamed, refresh = nav.top)
        val holder = rememberSaveableStateHolder()
        val home: @Composable (SettingsPage?) -> Unit = { selected ->
            holder.SaveableStateProvider(SettingsPage.Home.token) {
                SettingsHome(
                    model = homeModel,
                    heroHeight = heroHeight,
                    bottomPadding = bottomInset + 24.dp,
                    highlight = nav.highlight,
                    onHighlightShown = nav::highlightShown,
                    onOpen = { page -> if (twoPane) nav.showBeside(page) else nav.push(page) },
                    onSearch = { if (twoPane) nav.showBeside(SettingsPage.Search) else nav.push(SettingsPage.Search) },
                    onPair = onPairNew,
                    onRename = { renaming = true },
                    onFix = { item -> permissions.fix(item, nav::open) },
                    selected = selected,
                )
            }
        }
        val page: @Composable (SettingsPage) -> Unit = { shown ->
            Box(Modifier.fillMaxSize().padding(top = topInset)) {
                // The home list keeps its own saved state (its scroll), under its own key.
                if (shown == SettingsPage.Home) {
                    home(null)
                } else holder.SaveableStateProvider(shown.token) {
                    when (shown) {
                        SettingsPage.Home -> Unit
                        SettingsPage.Search -> SettingsSearchPage(
                            context = searchContext(rowContext, appearance, state),
                            devices = homeModel.devices,
                            bottomPadding = env.bottomPadding,
                            onBack = { nav.pop() },
                            onOpen = nav::open,
                            onOpenGuide = onOpenFeaturesGuide,
                        )
                        else -> SettingsPageContent(
                            page = shown,
                            env = env,
                            // Beside the list a first page has nowhere to go back to.
                            onBack = if (twoPane && nav.stack.size <= 2) null else ({ nav.pop() }),
                            highlight = nav.highlight,
                            onHighlightShown = nav::highlightShown,
                        )
                    }
                }
            }
        }
        if (twoPane) {
            Row(Modifier.fillMaxSize()) {
                Box(Modifier.width(LIST_PANE_WIDTH).fillMaxHeight().padding(top = topInset)) {
                    home(nav.stack.getOrNull(1)?.let { it.takeIf { p -> p.parent() == SettingsPage.Home } })
                }
                VerticalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                Box(Modifier.weight(1f).fillMaxHeight()) {
                    // Home is the list beside it: at home, and under Search, the first page shows here.
                    val first = SettingsPage.Section(SettingsSection.POWER)
                    val right = if (nav.atHome) first else nav.top
                    val under = nav.below(twoPane = true)?.let { if (it == SettingsPage.Home) first else it }
                    Pages(target = right, below = under, forward = nav.forward, reduced = reduced, onBack = { nav.pop() }) { page(it) }
                }
            }
        } else {
            Pages(target = nav.top, below = nav.below(twoPane = false), forward = nav.forward, reduced = reduced, onBack = { nav.pop() }) { page(it) }
        }
    }

    if (renaming && LocalOnShow.current) {
        OwnNameDialog(onDone = {
            renaming = false
            renamed++
        })
    }

    if (confirmQuit) {
        ConfirmDialog(
            title = stringResource(R.string.app_quit_confirm_title),
            text = stringResource(R.string.app_quit_confirm_text),
            confirm = stringResource(R.string.app_quit_confirm_action),
            onConfirm = {
                confirmQuit = false
                onQuitApp()
            },
            onDismiss = { confirmQuit = false },
        )
    }
    confirmUnpair?.let { device ->
        ConfirmDialog(
            title = stringResource(R.string.unpair_title, device.name),
            text = stringResource(R.string.unpair_text),
            confirm = stringResource(R.string.action_unpair),
            onConfirm = {
                confirmUnpair = null
                nav.home()
                onUnpair(device.id)
            },
            onDismiss = { confirmUnpair = null },
        )
    }
    if (confirmClearEverything) {
        ConfirmDialog(
            title = stringResource(R.string.data_clear_everything_dialog_title),
            text = stringResource(R.string.data_clear_everything_dialog_body),
            confirm = stringResource(R.string.data_clear_everything_confirm),
            onConfirm = {
                confirmClearEverything = false
                onClearEverything()
            },
            onDismiss = { confirmClearEverything = false },
        )
    }
}

/** How long a listener Android was told to run may take to connect before Settings says it's off. */
private const val LISTENER_GRACE_MS = 10_000L

/** Whether notification access is allowed and its listener is only still on its way ([LISTENER_GRACE_MS]). */
@Composable
private fun rememberListenerComing(connected: Boolean): Boolean {
    val context = LocalContext.current
    var coming by remember { mutableStateOf(!connected && NotificationListener.hasAccess(context)) }
    LaunchedEffect(connected) {
        coming = !connected && NotificationListener.hasAccess(context)
        if (coming) {
            delay(LISTENER_GRACE_MS)
            coming = false
        }
    }
    return coming
}

/**
 * The least height of the big title: more on a tall phone so the first rows land under the
 * thumb, a little more with large text. A phone on its side has no room for it: 0, and the
 * bar has the title. It's a least height, so the words are never cut.
 */
internal fun heroHeightFor(screenHeightDp: Int, fontScale: Float): Dp {
    if (screenHeightDp < 480) return 0.dp
    val base = when {
        screenHeightDp >= 860 -> 68
        screenHeightDp >= 720 -> 52
        else -> 36
    }
    return (base + if (fontScale >= 1.3f) 34 else 0).dp
}

/** Pages slide in from the side and settle; going back, they slide away. Reduced motion: a short fade. */
@Composable
private fun Pages(
    target: SettingsPage,
    below: SettingsPage?,
    forward: Boolean,
    reduced: Boolean,
    onBack: () -> Unit,
    content: @Composable (SettingsPage) -> Unit,
) {
    val side = if (LocalLayoutDirection.current == LayoutDirection.Rtl) -1 else 1
    BackContent(
        target = target,
        below = below,
        onBack = onBack,
        contentKey = { it.token },
        move = { _, _ ->
            // The old page's words are gone before the new one's can be read.
            when {
                reduced -> PageMove(arriveMs = Motion.FAST, leaveMs = Motion.FAST)
                forward -> PageMove(from = { 36.dp.toPx() * side }, to = { -14.dp.toPx() * side }, arriveAfterMs = 60, leaveMs = 90)
                else -> PageMove(from = { -14.dp.toPx() * side }, to = { 36.dp.toPx() * side }, arriveAfterMs = 60, leaveMs = 90)
            }
        },
        covered = { Covered.FRESH },
    ) { shown -> content(shown) }
}

/** Calls [refresh] each time this comes on show: a tab switch to it, the screen opening, or one over it closing. */
@Composable
internal fun RefreshAccessOnShow(refresh: () -> Unit) {
    LifecycleStartEffect(Unit) {
        refresh()
        onStopOrDispose { }
    }
}

/** What the running build and phone offer, for which rows show and what search finds. */
@Composable
private fun searchContext(rows: RowContext, appearance: Appearance, state: CoreState): RowContext {
    val context = LocalContext.current
    val allFiles = state.storageAllFilesAccess
    val onDemand by app.nectarlink.android.banking.AssistOnDemand.enabled.collectAsStateWithLifecycle()
    val elevated by Elevated.state.collectAsStateWithLifecycle()
    val offersOnDemand = offersAssistOnDemand(state, onDemand)
    val offersWireless = offersWirelessSwitch(state, elevated)
    val offersWatchdog = offersElevatedOptions(state)
    // How close and Measure show under an away limit that's on.
    val awayOn = state.proximitySettings.values.any { it.anyOn }
    val limits by app.nectarlink.android.notifications.BatteryLimits.flow(context).collectAsStateWithLifecycle()
    val hasBanks = BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && rows.otherServices &&
        app.nectarlink.android.banking.BankingPause.apps(context).isNotEmpty()
    val startup = BuildConfig.PLAY && (app.nectarlink.android.elevated.Elevated.isSetUp() ||
        app.nectarlink.android.clipboard.PhoneClipboard.startupSync(context) != null)
    return remember(rows, appearance, allFiles, limits.enabled, hasBanks, startup, offersOnDemand, offersWireless, offersWatchdog, awayOn) {
        val dynamic = android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S
        val wallpaper = dynamic && appearance.dynamicColor
        val bloom = appearance.theme == "bloom" || appearance.theme == "glass"
        val artwork = appearance.seed == "artwork"
        val black = bloom && !wallpaper && appearance.seed == "black"
        rows.copy(hiddenRows = buildSet {
            if (!hasBanks) add(SettingRow.BANKING_SERVICES)
            if (!startup) add(SettingRow.CLIP_STARTUP)
            if (allFiles) add(SettingRow.FOLDERS)
            if (!offersOnDemand) add(SettingRow.ON_DEMAND)
            if (!offersWireless) addAll(listOf(SettingRow.AUTO_WIRELESS, SettingRow.STAY_WITHOUT_WIFI))
            if (!offersWatchdog) add(SettingRow.WATCHDOG)
            if (!awayOn) addAll(listOf(SettingRow.AWAY_LEVEL, SettingRow.AWAY_MEASURE))
            if (!limits.enabled) addAll(listOf(SettingRow.LIMIT_UPPER, SettingRow.LIMIT_LOWER, SettingRow.LIMIT_SILENT, SettingRow.LIMIT_PC))
            if (!bloom || artwork || !dynamic) add(SettingRow.WALLPAPER_COLORS)
            if (!bloom || artwork || wallpaper) add(SettingRow.SWATCHES)
            if (!bloom) add(SettingRow.ARTWORK_COLOR)
            if (appearance.theme != "hive") add(SettingRow.COMB)
            if (appearance.mode == "light" || !(black || appearance.theme == "graphite" || appearance.theme == "hive")) {
                add(SettingRow.AMOLED)
            }
        })
    }
}

@Composable
private fun rememberRowContext(state: CoreState): RowContext {
    val context = LocalContext.current
    val unlock = remember { app.nectarlink.android.unlock.UnlockKeys.supported(context) }
    val updates = remember {
        (context.applicationContext as? app.nectarlink.android.NectarlinkApplication)?.updater?.enabled == true
    }
    // A phone with a stylus, or that had one: its Stylus page stays once seen (#1247).
    val hasStylus = remember { app.nectarlink.android.ui.remote.hasStylus() }
    LaunchedEffect(hasStylus) { if (hasStylus) app.nectarlink.android.ui.remote.PcPenPrefs.markStylusSeen(context) }
    val stylus = remember(hasStylus) { hasStylus || app.nectarlink.android.ui.remote.PcPenPrefs.wasStylusSeen(context) }
    val rightToLeft = AppLanguage.readsRightToLeft(LocalConfiguration.current)
    return remember(state.hideElevated, unlock, updates, stylus, rightToLeft) {
        RowContext(
            play = BuildConfig.PLAY,
            backup = StoreCapabilities.backup(),
            bankingPause = BuildConfig.BANKING_PAUSE,
            updates = updates,
            allFilesOffered = app.nectarlink.android.storage.PhoneStorage.offersAllFiles(),
            languagePicker = AppLanguage.supported,
            unlockSupported = unlock,
            elevatedSetupShown = !state.hideElevated,
            privacyPage = app.nectarlink.android.ui.Link.PRIVACY.url.isNotEmpty(),
            otherServices = BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY &&
                app.nectarlink.android.banking.BankingServiceChoices.available,
            stylus = stylus,
            rightToLeft = rightToLeft,
        )
    }
}

/** This phone's own name on the devices it's paired with (#648). */
@Composable
private fun OwnNameDialog(onDone: () -> Unit) {
    val context = LocalContext.current
    val core = (context.applicationContext as app.nectarlink.android.NectarlinkApplication).core
    val systemName = remember { app.nectarlink.android.core.systemDeviceName(context) }
    var input by rememberSaveable { mutableStateOf(app.nectarlink.android.ui.Preferences.ownName(context)) }
    AlertDialog(
        onDismissRequest = onDone,
        containerColor = glassModalContainerColor(),
        title = { Text(stringResource(R.string.settings_own_name)) },
        text = {
            OutlinedTextField(
                value = input,
                onValueChange = { input = it.take(64) },
                placeholder = { Text(systemName) },
                supportingText = { Text(stringResource(R.string.settings_own_name_hint, systemName)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
        },
        confirmButton = {
            TextButton(onClick = {
                core.setOwnName(input.trim())
                onDone()
            }) { Text(stringResource(R.string.action_done)) }
        },
        dismissButton = { TextButton(onClick = onDone) { Text(stringResource(R.string.action_cancel)) } },
    )
}

/** The label for a Stop looking after choice ([app.nectarlink.android.core.ReconnectPolicy.GIVE_UP_CHOICES]). */
@StringRes
internal fun giveUpLabel(minutes: Int): Int = when (minutes) {
    15 -> R.string.reconnect_give_up_15_min
    60 -> R.string.reconnect_give_up_1_hour
    240 -> R.string.reconnect_give_up_4_hours
    else -> R.string.reconnect_give_up_never_stop
}

/** A row of up to three choices, one picked. Longer lists open a sheet instead. */
@Composable
internal fun Choice(options: List<Pair<String, String>>, selected: String, enabled: Boolean = true, onSelect: (String) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val graphite = LocalGraphiteTheme.current
    // Graphite's ink and paper are all it has to show which one is picked.
    val colors = if (graphite) {
        SegmentedButtonDefaults.colors(activeContainerColor = scheme.primary, activeContentColor = scheme.onPrimary)
    } else {
        SegmentedButtonDefaults.colors()
    }
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        options.forEachIndexed { index, (value, label) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { onSelect(value) },
                enabled = enabled,
                shape = segmentShape(index, options.size),
                colors = colors,
                icon = {},
            ) { Text(label, maxLines = 1) }
        }
    }
}

/** The home list's model from the phone's state and the app's settings. */
@Composable
private fun settingsHomeModel(env: SettingsEnv, needs: List<NeedsYou>, off: Int, renamed: Int, refresh: SettingsPage): SettingsHomeModel {
    val state = env.state
    val resources = LocalResources.current
    val context = LocalContext.current
    val limits by app.nectarlink.android.notifications.BatteryLimits.flow(context).collectAsStateWithLifecycle()
    // Read again whenever the page changes: coming back from where they're picked.
    val receivedIn = receivedFolderName(context, refresh)
    val language = if (AppLanguage.supported) {
        val tag = remember { AppLanguage.current(context) }
        AppLanguage.languages.firstOrNull { it.first == tag }?.second
    } else {
        null
    }
    val systemName = remember { app.nectarlink.android.core.systemDeviceName(context) }
    val ownName = remember(renamed) { app.nectarlink.android.ui.Preferences.ownName(context) }.ifBlank { systemName }
    val dailyCount = remember(refresh) { app.nectarlink.android.diag.Reports.dailyCountOn(context) }
    val level = powerLevel(env.elevatedRunning, env.assistOn)
    val names = shownNames(state.devices)
    val inputs = SummaryInputs(
        level = level,
        off = off,
        notificationAccess = state.notificationAccess,
        quietWhileUsingPc = env.quietWhileUsingPc,
        callsOff = listOf(state.callAccess, state.contactsAccess, state.smsAccess).count { !it },
        clipboardInBackground = state.hasElevatedCapability(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC),
        localSend = state.localsendEnabled,
        receivedIn = receivedIn,
        resolution = env.screenResolution,
        frameRate = env.screenFrameRate,
        touchpad = env.touchpadSensitivity,
        buffer = bufferLabel(env.pcSoundBufferMs),
        pcMedia = env.pcMediaNotification,
        usbOnly = state.usbOnly,
        mobileData = state.awayMode,
        bluetooth = state.bluetoothLink,
        runInBackground = env.backgroundServiceEnabled,
        backgroundUnrestricted = state.backgroundUnrestricted,
        unplugAt = limits.upper.takeIf { limits.enabled && limits.upperOn },
        themeName = themeName(env.appearance.theme, resources),
        mode = modeLabel(env.appearance.mode),
        language = language,
        timeline = timelineLabel(state.timelineRetentionDays),
        dailyCount = dailyCount,
        version = BuildConfig.VERSION_NAME,
    )
    return SettingsHomeModel(
        devices = state.devices.map { SettingsDevice(it.id, names[it.id] ?: it.name, isPc = !it.isAndroid, online = it.online) },
        ownName = ownName,
        needs = needs,
        level = level,
        summaries = SettingsSection.entries.associateWith { sectionSummary(it, inputs) },
        everythingAllowed = off == 0,
    )
}

@StringRes
internal fun bufferLabel(ms: Int): Int = when {
    ms >= 200 -> R.string.settings_buffer_high
    ms >= 100 -> R.string.settings_buffer_medium
    else -> R.string.settings_buffer_low
}

@StringRes
internal fun modeLabel(mode: String): Int = when (mode) {
    "light" -> R.string.mode_light
    "dark" -> R.string.mode_dark
    else -> R.string.mode_system
}

/** How long the Timeline keeps things: 0 keeps everything. */
@StringRes
internal fun timelineLabel(days: UInt): Int = when (days) {
    30u -> R.string.settings_keep_30_days
    365u -> R.string.settings_keep_1_year
    0u -> R.string.settings_keep_always
    else -> R.string.settings_keep_90_days
}

internal fun themeName(theme: String, resources: android.content.res.Resources): String = when (theme) {
    "hive" -> resources.getString(R.string.theme_hive)
    "bloom" -> resources.getString(R.string.theme_bloom)
    // Glass is a name, the same in every language.
    "glass" -> "Glass"
    else -> resources.getString(R.string.theme_graphite)
}
