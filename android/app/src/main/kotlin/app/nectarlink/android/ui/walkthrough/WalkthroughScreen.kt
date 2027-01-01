// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope.SlideDirection
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.snap
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.PairingState
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.ui.NetworkReason
import app.nectarlink.android.ui.askingForNetwork
import app.nectarlink.android.ui.kit.PAGE_MAX_WIDTH
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.services.client.NectarlinkServiceContract
import app.nectarlink.android.ui.pairing.PairingActions
import app.nectarlink.android.ui.theme.LocalReducedMotion

/** What the progress row and the buttons take of the window's height. */
private val CHROME_HEIGHT = 116.dp

/** Sideways the picture sits beside the step, so the page may be wider. */
private val WIDE_MAX_WIDTH = 960.dp

private val STAGE_HEIGHT = 128.dp

/** The picture's width beside the step. */
private val STAGE_WIDTH = 260.dp

/**
 * First-run setup walkthrough screen with 5 steps:
 * 1. Welcome
 * 2. Permissions
 * 3. Pair with your PC
 * 4. Choose your power level (Standard, Assist, Elevated)
 * 5. Setup complete
 */
@Composable
fun WalkthroughScreen(
    state: CoreState,
    step: WalkthroughStep,
    pairingActions: PairingActions,
    onStepChange: (WalkthroughStep) -> Unit,
    onSkip: () -> Unit,
    onFinishToHome: () -> Unit,
    onOpenFeaturesGuide: () -> Unit,
    onAccessChanged: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val reducedMotion = LocalReducedMotion.current

    BackHandler(enabled = step.previous != null) {
        step.previous?.let(onStepChange)
    }

    // A PC's code scanned with the camera pairs from whatever step setup is at: the code to
    // compare is on the pairing step. What that passed over comes after it. One that starts
    // on a later step goes back there, or Done would end it without a word.
    var passedOver by rememberSaveable { mutableStateOf(false) }
    val pairing = pairsNow(state.pairing)
    LaunchedEffect(pairing) {
        if (pairing && step != WalkthroughStep.Pair) {
            passedOver = step < WalkthroughStep.Pair
            onStepChange(WalkthroughStep.Pair)
        }
    }
    val goOn: () -> Unit = {
        if (step == WalkthroughStep.Pair && passedOver) {
            passedOver = false
            onStepChange(WalkthroughStep.Permissions)
        } else {
            step.next?.let(onStepChange)
        }
    }

    fun checkPostNotifGranted(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
                PackageManager.PERMISSION_GRANTED
        } else {
            true
        }

    var postNotifGranted by remember { mutableStateOf(checkPostNotifGranted()) }
    val lifecycleOwner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner, state.notificationAccess) {
        postNotifGranted = checkPostNotifGranted()
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME) {
                postNotifGranted = checkPostNotifGranted()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    val notifyAccessAndPostNotifChanged: () -> Unit = {
        postNotifGranted = checkPostNotifGranted()
        onAccessChanged()
    }

    val permissionGrantedFlags = remember(
        state.notificationAccess,
        postNotifGranted,
        state.backgroundUnrestricted,
        state.callAccess,
        state.smsAccess,
        state.contactsAccess,
        state.photoAccess,
        state.storageAllFilesAccess,
        state.storageSafFolders,
        state.inputAccess,
        state.assistBlocked,
        state.elevated,
        state.romServiceAvailable,
        state.romServiceCapabilities,
    ) {
        listOf(
            state.notificationAccess && postNotifGranted,
            state.backgroundUnrestricted,
            state.callAccess,
            state.smsAccess,
            state.photoAccess,
            state.storageAllFilesAccess || state.storageSafFolders.isNotEmpty(),
            // Nothing to grant where the system won't run it (#541).
            state.inputAccess || state.assistBlocked ||
                state.hasElevatedCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION),
        )
    }

    // Android's prompt is in the middle of the screen, so the reason for it takes the picture's place above.
    val networkAsked = step == WalkthroughStep.Pair && askingForNetwork(onAccessChanged)

    val hasPairedPc = state.devices.isNotEmpty() || state.pairing is PairingState.Paired
    val activeTierIndex = when {
        state.hideElevated -> if (state.inputAccess) 1 else 0
        state.elevated -> 2
        state.inputAccess -> 1
        else -> 0
    }

    Surface(
        modifier = modifier.fillMaxSize(),
        color = MaterialTheme.colorScheme.background,
    ) {
        Column(
            modifier = Modifier
                .wrapContentWidth()
                .widthIn(max = if (LocalConfiguration.current.let { it.screenWidthDp > it.screenHeightDp }) WIDE_MAX_WIDTH else PAGE_MAX_WIDTH)
                .fillMaxSize()
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(horizontal = 20.dp, vertical = 12.dp),
        ) {
            WalkthroughTopProgressRow(
                currentStep = step,
                onSelectStep = onStepChange,
                onSkip = onSkip,
            )
            Spacer(Modifier.height(4.dp))

            BoxWithConstraints(Modifier.weight(1f)) {
                val place = if (networkAsked) {
                    StagePlace.NONE
                } else {
                    stagePlace(maxWidth, maxHeight + CHROME_HEIGHT, LocalDensity.current.fontScale)
                }
                val stage: @Composable (Modifier) -> Unit = { stageModifier ->
                    HoneycombCellStage(
                        step = step,
                        permissionGrantedFlags = permissionGrantedFlags,
                        hasPairedPc = hasPairedPc,
                        activeTierIndex = activeTierIndex,
                        hideElevated = state.hideElevated,
                        reducedMotion = reducedMotion,
                        modifier = stageModifier.height(STAGE_HEIGHT),
                    )
                }
                val content: @Composable (Modifier) -> Unit = { contentModifier ->
                    AnimatedContent(
                        targetState = step,
                        transitionSpec = {
                            val change = if (reducedMotion) {
                                fadeIn(snap()) togetherWith fadeOut(snap())
                            } else {
                                // On to the next step comes from the side it's read towards, back from the other.
                                val towards = if (targetState.index >= initialState.index) SlideDirection.Start else SlideDirection.End
                                (fadeIn(Motion.fade(delayMs = 60)) + slideIntoContainer(towards, Motion.gentle()) { it / 9 }) togetherWith
                                    (fadeOut(Motion.fade(90)) + slideOutOfContainer(towards, Motion.gentle()) { it / 9 })
                            }
                            change using SizeTransform(clip = false)
                        },
                        modifier = contentModifier,
                        label = "walkthrough_step",
                    ) { targetStep ->
                        when (targetStep) {
                            WalkthroughStep.Welcome -> WelcomeStepContent()
                            WalkthroughStep.Permissions -> PermissionsStepContent(
                                state = state,
                                postNotifGranted = postNotifGranted,
                                onAccessChanged = notifyAccessAndPostNotifChanged,
                            )
                            WalkthroughStep.Pair -> if (networkAsked) {
                                NetworkReason()
                            } else {
                                PairStepContent(
                                    state = state,
                                    actions = pairingActions,
                                    onContinue = goOn,
                                )
                            }
                            WalkthroughStep.PowerLevel -> PowerLevelStepContent(
                                state = state,
                                onAccessChanged = notifyAccessAndPostNotifChanged,
                            )
                            WalkthroughStep.Done -> DoneStepContent(
                                state = state,
                                postNotifGranted = postNotifGranted,
                            )
                        }
                    }
                }
                // The step keeps its place in the tree however the window turns, and with it the card
                // on show and Android's answer to a prompt that was open: only the room around it changes.
                when (place) {
                    StagePlace.TOP -> stage(Modifier.fillMaxWidth())
                    StagePlace.BESIDE -> stage(Modifier.width(STAGE_WIDTH))
                    StagePlace.NONE -> Unit
                }
                content(
                    Modifier.fillMaxSize().padding(
                        top = if (place == StagePlace.TOP) STAGE_HEIGHT + 14.dp else 0.dp,
                        start = if (place == StagePlace.BESIDE) STAGE_WIDTH + 20.dp else 0.dp,
                    ),
                )
            }

            WalkthroughFooterBar(
                step = step,
                hasPairedPc = hasPairedPc,
                onBack = step.previous?.let { prev -> { onStepChange(prev) } },
                onNext = goOn,
                onOpenFeaturesGuide = onOpenFeaturesGuide,
                onFinish = onFinishToHome,
            )
        }
    }
}

