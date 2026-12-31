// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.NetworkBlock
import app.nectarlink.android.ui.desk.DeskSession
import app.nectarlink.android.ui.kit.BackContent
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.Covered
import app.nectarlink.android.ui.kit.PageMove
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.pairing.PairingActions
import app.nectarlink.android.ui.pairing.openAppInfo
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.walkthrough.WalkthroughPersistence

/**
 * Shows the screen for [route], sliding a screen in over the tabs and back out to them.
 * Each route is its own composable; this only picks one and animates between them.
 */
@Composable
internal fun AppShell(
    route: ScreenRoute,
    /** The screen Back shows, or null where Back leaves the app. */
    below: ScreenRoute?,
    core: Core,
    state: CoreState,
    nav: AppNav,
    appearance: Appearance,
    preferences: Preferences,
    snackbar: SnackbarHostState,
    pairingActions: PairingActions,
    walkthroughPersistence: WalkthroughPersistence,
    showWhatsNewGuideBanner: Boolean,
    crash: CrashCardState,
    deskSession: DeskSession,
    starAskedNow: Boolean,
    volumeKeyTick: Int,
    onQuitApp: () -> Unit,
) {
    val reducedMotion = LocalReducedMotion.current
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    // What a tab showed stays while another screen is over it: Settings its page and place,
    // Home where it was scrolled to.
    val kept = rememberSaveableStateHolder()
    BackContent(
        target = route,
        below = below,
        onBack = { nav.close(route, core) },
        contentKey = { it },
        move = { from, to ->
            val side = if (rtl) -1 else 1
            when {
                reducedMotion || from is ScreenRoute.Starting -> null
                to !is ScreenRoute.Main && from is ScreenRoute.Main ->
                    PageMove(from = { it * 0.08f * side }, to = { it * -0.04f * side })
                to is ScreenRoute.Main && from !is ScreenRoute.Main ->
                    PageMove(from = { it * -0.04f * side }, to = { it * 0.08f * side })
                else -> PageMove()
            }
        },
        covered = ::whenCovered,
    ) { shown ->
        when (shown) {
            ScreenRoute.Starting -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                if (reducedMotion) {
                    CircularProgressIndicator(progress = { 0.75f })
                } else {
                    CircularProgressIndicator()
                }
            }
            is ScreenRoute.Failed -> FailedScreen(
                message = shown.message,
                onTryAgain = core::start,
                onReport = { nav.reportOpen = true },
            )
            ScreenRoute.Walkthrough -> WalkthroughRoute(
                core = core,
                state = state,
                nav = nav,
                preferences = preferences,
                snackbar = snackbar,
                pairingActions = pairingActions,
                walkthroughPersistence = walkthroughPersistence,
            )
            ScreenRoute.FeaturesGuide -> FeaturesGuideRoute(
                core = core,
                state = state,
                nav = nav,
                preferences = preferences,
                snackbar = snackbar,
            )
            ScreenRoute.Report -> ReportRoute(core = core, state = state, nav = nav, snackbar = snackbar)
            is ScreenRoute.YourReports -> YourReportsRoute(focus = shown.focus, nav = nav, snackbar = snackbar)
            ScreenRoute.Pairing -> PairingRoute(core = core, state = state, nav = nav, pairingActions = pairingActions)
            is ScreenRoute.Chat -> {
                val dev = state.device(shown.deviceId) ?: return@BackContent
                ChatRoute(device = dev, core = core, nav = nav, snackbar = snackbar)
            }
            ScreenRoute.Timeline -> TimelineRoute(core = core, state = state, nav = nav, snackbar = snackbar)
            ScreenRoute.ClipboardHistory -> ClipboardHistoryRoute(core = core, state = state, nav = nav, snackbar = snackbar)
            is ScreenRoute.Webcam -> {
                val dev = state.device(shown.pcId) ?: return@BackContent
                WebcamRoute(device = dev, core = core, nav = nav, snackbar = snackbar)
            }
            is ScreenRoute.Recorder -> {
                val dev = state.device(shown.pcId) ?: return@BackContent
                RecorderRoute(device = dev, core = core, state = state, nav = nav, snackbar = snackbar)
            }
            is ScreenRoute.Deck -> {
                val dev = state.device(shown.pcId) ?: return@BackContent
                DeckRoute(device = dev, core = core, nav = nav, preferences = preferences, snackbar = snackbar)
            }
            is ScreenRoute.Desk -> {
                val dev = state.device(shown.pcId) ?: return@BackContent
                // The screen it opened can show the bars as it slides away; the clock hides them again once it's in.
                DeskRoute(
                    device = dev,
                    core = core,
                    nav = nav,
                    appearance = appearance,
                    preferences = preferences,
                    session = deskSession,
                    settled = this@BackContent.settled,
                    volumeKeyTick = volumeKeyTick,
                )
            }
            is ScreenRoute.Remote -> {
                val dev = state.device(shown.pcId) ?: return@BackContent
                RemoteRoute(device = dev, core = core, nav = nav, preferences = preferences, snackbar = snackbar)
            }
            ScreenRoute.Main -> kept.SaveableStateProvider("main") {
                MainRoute(
                    core = core,
                    state = state,
                    nav = nav,
                    appearance = appearance,
                    preferences = preferences,
                    snackbar = snackbar,
                    showWhatsNewGuideBanner = showWhatsNewGuideBanner,
                    crash = crash,
                    starAskedNow = starAskedNow,
                    onQuitApp = onQuitApp,
                )
            }
        }
    }
}

/**
 * What becomes of [route] under another screen. The ones that hold the camera, the window's bars or
 * brightness, or a PC's screen let go of it, and a chat under another isn't being read.
 */
private fun whenCovered(route: ScreenRoute): Covered = when (route) {
    ScreenRoute.Main,
    ScreenRoute.FeaturesGuide,
    ScreenRoute.Report,
    is ScreenRoute.YourReports,
    ScreenRoute.Timeline,
    ScreenRoute.ClipboardHistory,
    is ScreenRoute.Failed,
    -> Covered.KEPT
    ScreenRoute.Starting,
    ScreenRoute.Walkthrough,
    ScreenRoute.Pairing,
    is ScreenRoute.Chat,
    is ScreenRoute.Webcam,
    is ScreenRoute.Recorder,
    is ScreenRoute.Deck,
    is ScreenRoute.Desk,
    is ScreenRoute.Remote,
    -> Covered.GONE
}

/** The core couldn't start: what happened, and what to do about it. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FailedScreen(message: String, onTryAgain: () -> Unit, onReport: () -> Unit) {
    val context = LocalContext.current
    // Without any socket the core can't start, and restarting the phone changes nothing.
    val networkOff = remember(message) { NetworkBlock.now(context) == NetworkBlock.PERMISSION }
    Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(24.dp), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 480.dp).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                stringResource(R.string.core_failed_title),
                style = MaterialTheme.typography.headlineSmall,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                stringResource(if (networkOff) R.string.network_permission_off else R.string.core_failed_text),
                style = MaterialTheme.typography.bodyMedium,
            )
            // The error in its own words, for whoever helps.
            SelectionContainer {
                Text(message, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 8.dp)) {
                Button(onClick = onTryAgain) { Text(stringResource(R.string.action_try_again)) }
                if (networkOff) {
                    TextButton(onClick = { openAppInfo(context) }) { Text(stringResource(R.string.action_app_info)) }
                }
                TextButton(onClick = onReport) { Text(stringResource(R.string.report_title)) }
            }
        }
    }
}
