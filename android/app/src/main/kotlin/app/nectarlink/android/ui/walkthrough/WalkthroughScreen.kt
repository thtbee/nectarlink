// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.walkthrough

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.PairingState
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.services.client.NectarlinkServiceContract
import app.nectarlink.android.ui.pairing.PairingActions
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion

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
    val isGlass = LocalGlassTheme.current

    BackHandler(enabled = step.previous != null) {
        step.previous?.let(onStepChange)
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
                .fillMaxSize()
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(horizontal = 20.dp, vertical = 12.dp),
        ) {
            WalkthroughTopProgressRow(
                currentStep = step,
                onSelectStep = onStepChange,
                onSkip = onSkip,
            )
            Spacer(Modifier.height(12.dp))

            HoneycombCellStage(
                step = step,
                permissionGrantedFlags = permissionGrantedFlags,
                hasPairedPc = hasPairedPc,
                activeTierIndex = activeTierIndex,
                hideElevated = state.hideElevated,
                isGlass = isGlass,
                reducedMotion = reducedMotion,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(128.dp),
            )
            Spacer(Modifier.height(14.dp))

            AnimatedContent(
                targetState = step,
                transitionSpec = {
                    if (reducedMotion) {
                        fadeIn(tween(0)) togetherWith fadeOut(tween(0))
                    } else {
                        fadeIn(tween(180)) togetherWith fadeOut(tween(140))
                    }
                },
                // Content scrolled up fades out under the stage instead of being cut mid-line.
                modifier = Modifier
                    .weight(1f)
                    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                    .drawWithContent {
                        drawContent()
                        val fade = 20.dp.toPx()
                        drawRect(
                            brush = Brush.verticalGradient(
                                0f to Color.Transparent,
                                fade / size.height.coerceAtLeast(1f) to Color.Black,
                            ),
                            blendMode = BlendMode.DstIn,
                        )
                    },
                label = "walkthrough_step",
            ) { targetStep ->
                when (targetStep) {
                    WalkthroughStep.Welcome -> WelcomeStepContent(
                        isGlass = isGlass,
                    )
                    WalkthroughStep.Permissions -> PermissionsStepContent(
                        state = state,
                        postNotifGranted = postNotifGranted,
                        isGlass = isGlass,
                        onAccessChanged = notifyAccessAndPostNotifChanged,
                    )
                    WalkthroughStep.Pair -> if (!app.nectarlink.android.ui.askingForNetwork(onAccessChanged)) PairStepContent(
                        state = state,
                        actions = pairingActions,
                        isGlass = isGlass,
                        onContinue = { onStepChange(WalkthroughStep.PowerLevel) },
                    )
                    WalkthroughStep.PowerLevel -> PowerLevelStepContent(
                        state = state,
                        isGlass = isGlass,
                        onAccessChanged = notifyAccessAndPostNotifChanged,
                    )
                    WalkthroughStep.Done -> DoneStepContent(
                        state = state,
                        postNotifGranted = postNotifGranted,
                        isGlass = isGlass,
                    )
                }
            }

            WalkthroughFooterBar(
                step = step,
                hasPairedPc = hasPairedPc,
                onBack = step.previous?.let { prev -> { onStepChange(prev) } },
                onNext = {
                    step.next?.let(onStepChange)
                },
                onOpenFeaturesGuide = onOpenFeaturesGuide,
                onFinish = onFinishToHome,
            )
        }
    }
}

