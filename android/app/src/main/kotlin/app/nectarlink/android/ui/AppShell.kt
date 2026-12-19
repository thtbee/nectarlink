// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.ui.desk.DeskSession
import app.nectarlink.android.ui.pairing.PairingActions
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
    slideKeyTick: Int,
    onDeskCoversBackdrop: (Boolean) -> Unit,
    onQuitApp: () -> Unit,
) {
    val reducedMotion = LocalReducedMotion.current
    AnimatedContent(
        targetState = route,
        transitionSpec = {
            if (reducedMotion || initialState is ScreenRoute.Starting) {
                EnterTransition.None togetherWith ExitTransition.None
            } else {
                val enteringSubScreen = targetState !is ScreenRoute.Main && initialState is ScreenRoute.Main
                val returningToMain = targetState is ScreenRoute.Main && initialState !is ScreenRoute.Main
                val spatialSpring = androidx.compose.animation.core.spring<androidx.compose.ui.unit.IntOffset>(
                    dampingRatio = androidx.compose.animation.core.Spring.DampingRatioNoBouncy,
                    stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow,
                )
                val scaleSpring = androidx.compose.animation.core.spring<Float>(
                    dampingRatio = androidx.compose.animation.core.Spring.DampingRatioNoBouncy,
                    stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow,
                )
                when {
                    enteringSubScreen -> (
                        fadeIn(tween(210, easing = FastOutSlowInEasing)) +
                            slideInHorizontally(animationSpec = spatialSpring) { (it * 0.08f).toInt() } +
                            scaleIn(initialScale = 0.95f, animationSpec = scaleSpring)
                        ) togetherWith (
                        fadeOut(tween(150)) +
                            slideOutHorizontally(animationSpec = spatialSpring) { -(it * 0.04f).toInt() } +
                            scaleOut(targetScale = 0.97f, animationSpec = scaleSpring)
                        )
                    returningToMain -> (
                        fadeIn(tween(200, easing = FastOutSlowInEasing)) +
                            slideInHorizontally(animationSpec = spatialSpring) { -(it * 0.04f).toInt() } +
                            scaleIn(initialScale = 0.97f, animationSpec = scaleSpring)
                        ) togetherWith (
                        fadeOut(tween(150)) +
                            slideOutHorizontally(animationSpec = spatialSpring) { (it * 0.08f).toInt() } +
                            scaleOut(targetScale = 0.95f, animationSpec = scaleSpring)
                        )
                    else -> fadeIn(tween(200)) togetherWith fadeOut(tween(150))
                }
            }
        },
        label = "screen_route",
    ) { shown ->
        when (shown) {
            ScreenRoute.Starting -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                if (reducedMotion) {
                    CircularProgressIndicator(progress = { 0.75f })
                } else {
                    CircularProgressIndicator()
                }
            }
            is ScreenRoute.Failed -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(stringResource(R.string.core_failed, shown.message))
            }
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
                val dev = state.device(shown.deviceId) ?: return@AnimatedContent
                ChatRoute(device = dev, core = core, nav = nav, snackbar = snackbar)
            }
            is ScreenRoute.Webcam -> {
                val dev = state.device(shown.pcId) ?: return@AnimatedContent
                WebcamRoute(device = dev, core = core, nav = nav, snackbar = snackbar)
            }
            is ScreenRoute.Recorder -> {
                val dev = state.device(shown.pcId) ?: return@AnimatedContent
                RecorderRoute(device = dev, core = core, state = state, nav = nav, snackbar = snackbar)
            }
            is ScreenRoute.Deck -> {
                val dev = state.device(shown.pcId) ?: return@AnimatedContent
                DeckRoute(device = dev, core = core, nav = nav, snackbar = snackbar)
            }
            is ScreenRoute.Desk -> {
                val dev = state.device(shown.pcId) ?: return@AnimatedContent
                // The screen it opened can show the bars as it slides away; the clock hides them again once it's in.
                @OptIn(androidx.compose.animation.ExperimentalAnimationApi::class)
                val settled = transition.currentState == androidx.compose.animation.EnterExitState.Visible &&
                    transition.targetState == androidx.compose.animation.EnterExitState.Visible
                DeskRoute(
                    device = dev,
                    core = core,
                    nav = nav,
                    appearance = appearance,
                    preferences = preferences,
                    session = deskSession,
                    settled = settled,
                    slideKeyTick = slideKeyTick,
                    onDeskCoversBackdrop = onDeskCoversBackdrop,
                )
            }
            is ScreenRoute.Remote -> {
                val dev = state.device(shown.pcId) ?: return@AnimatedContent
                RemoteRoute(device = dev, core = core, nav = nav, preferences = preferences, snackbar = snackbar)
            }
            ScreenRoute.Main -> MainRoute(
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
