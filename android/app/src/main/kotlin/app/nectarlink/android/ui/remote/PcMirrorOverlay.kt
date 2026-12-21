// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.core.PenTool

/**
 * The message over the picture while there's none to show: connecting, a
 * failed capture (with a way to choose another source or try again), or a
 * secure screen on the PC that it won't share.
 */
@Composable
internal fun BoxScope.PcMirrorStatusCard(
    pcName: String,
    captureFailed: Boolean,
    secureScreen: Core.PcMirrorSecureScreenState?,
    chooseAfterFailure: (() -> Unit)?,
    isFullScreen: Boolean,
    onExitFullScreen: () -> Unit,
    onTryAgain: () -> Unit,
) {
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp),
        modifier = Modifier
            .align(Alignment.Center)
            .widthIn(max = 360.dp)
            .padding(horizontal = 16.dp)
            .background(MaterialTheme.colorScheme.surfaceContainerHigh, RoundedCornerShape(16.dp))
            .padding(horizontal = 20.dp, vertical = 16.dp),
    ) {
        if (captureFailed) {
            Text(
                text = stringResource(
                    if (chooseAfterFailure != null) R.string.pc_mirror_source_unavailable
                    else R.string.pc_mirror_capture_failed,
                ),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurface,
            )
            if (chooseAfterFailure != null) {
                TextButton(onClick = {
                    if (isFullScreen) onExitFullScreen()
                    chooseAfterFailure()
                }) {
                    Text(stringResource(R.string.pc_mirror_choose_source))
                }
            } else {
                TextButton(onClick = onTryAgain) {
                    Text(stringResource(R.string.action_try_again))
                }
            }
        } else if (secureScreen != null) {
            Text(
                text = stringResource(
                    if (secureScreen.locked) R.string.pc_mirror_pc_locked
                    else R.string.pc_mirror_secure_screen,
                ),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurface,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        } else {
            CircularProgressIndicator(
                modifier = Modifier.size(28.dp),
                strokeWidth = 2.5.dp,
            )
            Text(
                text = stringResource(R.string.pc_mirror_connecting, pcName),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurface,
            )
        }
    }
}

/** Mouse mode's pointer ring: marks where the next click lands, independent of stream lag. */
@Composable
internal fun MouseRing(state: PcMirrorViewState, aspect: Float) {
    Canvas(modifier = Modifier.fillMaxSize()) {
        val vp = PcMirrorMath.computeVideoViewport(size.width, size.height, aspect)
        val (cx, cy) = MouseModeMath.pointerInContainer(state.pointerPos, vp, state.zoom)
        val center = Offset(cx, cy)
        val radius = 12.dp.toPx()
        if (state.mouseHolding) {
            drawCircle(
                color = Color.White.copy(alpha = 0.22f),
                radius = radius,
                center = center,
            )
        }
        drawCircle(
            color = Color.Black.copy(alpha = 0.72f),
            radius = radius,
            center = center,
            style = Stroke(width = 4.dp.toPx()),
        )
        drawCircle(
            color = Color.White,
            radius = radius,
            center = center,
            style = Stroke(width = 2.dp.toPx()),
        )
    }
}

/**
 * The pen's hover ring: where the tip lands, before the PC's cursor comes
 * back in the video. It shows at once when [shown], and fades as the tip
 * touches or the pen goes.
 */
@Composable
internal fun PenRing(state: PcMirrorViewState, shown: Boolean, reducedMotion: Boolean, aspect: Float) {
    val ringAlpha by animateFloatAsState(
        targetValue = if (shown) 1f else 0f,
        // It shows at once, and fades as the tip touches or the pen goes.
        animationSpec = tween(if (shown || reducedMotion) 0 else PenMath.RING_FADE_MS),
        label = "penRing",
    )
    Canvas(modifier = Modifier.fillMaxSize()) {
        val mark = state.penMark ?: return@Canvas
        val vp = PcMirrorMath.computeVideoViewport(size.width, size.height, aspect)
        val (cx, cy) = MouseModeMath.pointerInContainer(PointerPos(mark.x, mark.y), vp, state.zoom)
        drawPenRing(Offset(cx, cy), eraser = mark.tool == PenTool.ERASER, alpha = ringAlpha)
    }
}

/**
 * Everything over the picture in the viewer's video box, bottom to top:
 * Mouse mode's one-time hint, the corner buttons (hidden controls, hide,
 * full screen), the handle that brings hidden full-screen controls back, and
 * the slim row of full-screen controls when the margins are too narrow for
 * rails.
 */
@Composable
internal fun BoxScope.PcMirrorControlsOverlay(
    state: PcMirrorViewState,
    mouseActive: Boolean,
    reducedMotion: Boolean,
    isFullScreen: Boolean,
    controlsEnabled: Boolean,
    captureFailed: Boolean,
    customFullscreen: Boolean,
    controlsHidden: Boolean,
    // The controls sit in the bar of icons under the picture instead (upright).
    iconBar: Boolean,
    hiddenActions: List<ViewerButton>,
    showOverlayControls: Boolean,
    overlayVisible: Boolean,
    touchExplorationEnabled: Boolean,
    overlayActions: List<ScreenAction>,
    buttons: Map<ScreenAction, ViewerButton>,
    safeDrawing: WindowInsets,
    fullScreenLabel: String,
    exitFullScreenLabel: String,
    hideControlsLabel: String,
    penTaken: () -> Boolean,
    onBumpOverlay: () -> Unit,
    onHideControls: () -> Unit,
    onHideOverlay: () -> Unit,
    onRevealControls: () -> Unit,
    onEnterFullScreen: () -> Unit,
    onExitFullScreen: () -> Unit,
) {
    val mouseHintText = stringResource(R.string.pc_mirror_mouse_hint)
    val showControlsLabel = stringResource(R.string.pc_mirror_show_controls)
    // One-time hint the first time the user enters Mouse mode.
    if (mouseActive) {
        AnimatedVisibility(
            visible = state.showMouseHint,
            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(horizontal = 20.dp, vertical = 14.dp),
        ) {
            Text(
                text = mouseHintText,
                style = MaterialTheme.typography.labelMedium,
                color = Color.White,
                textAlign = TextAlign.Center,
                modifier = Modifier
                    .background(Color.Black.copy(alpha = 0.72f), RoundedCornerShape(16.dp))
                    .padding(horizontal = 14.dp, vertical = 8.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }

    // Keep the full-screen exit and hidden actions reachable even with empty panels.
    val cornerInsets = if (isFullScreen) {
        Modifier.windowInsetsPadding(safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.End))
    } else {
        Modifier
    }
    val showCornerControls = !iconBar && if (isFullScreen) customFullscreen && !controlsHidden else !captureFailed
    if (controlsEnabled && showCornerControls) {
        Row(
            modifier = Modifier.align(if (isFullScreen) Alignment.TopEnd else Alignment.BottomEnd)
                .then(cornerInsets).padding(10.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (hiddenActions.isNotEmpty()) HiddenScreenControls(hiddenActions)
            if (isFullScreen) {
                IconButton(
                    onClick = onHideControls,
                    colors = IconButtonDefaults.iconButtonColors(
                        containerColor = Color.Black.copy(alpha = 0.58f),
                        contentColor = Color.White,
                    ),
                    modifier = Modifier.size(38.dp).semantics {
                        contentDescription = hideControlsLabel
                    },
                ) {
                    Icon(
                        painter = painterResource(NectarIcons.VisibilityOff),
                        contentDescription = null,
                        tint = Color.White,
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
            IconButton(
                onClick = {
                    if (isFullScreen) onExitFullScreen()
                    else onEnterFullScreen()
                },
                colors = IconButtonDefaults.iconButtonColors(
                    containerColor = Color.Black.copy(alpha = 0.58f),
                    contentColor = Color.White,
                ),
                modifier = Modifier.size(38.dp).semantics {
                    contentDescription = if (isFullScreen) exitFullScreenLabel else fullScreenLabel
                },
            ) {
                ExpandCollapseIcon(isFullScreen)
            }
        }
    }

    // Faint top-edge handle when full-screen controls were hidden for immersion (#1308).
    if (isFullScreen && controlsEnabled && !captureFailed && controlsHidden) {
        OverlayHandle(
            description = showControlsLabel,
            onClick = onRevealControls,
            insets = safeDrawing,
            modifier = Modifier.align(Alignment.TopCenter).palmGuard(state.pen, penTaken),
        )
    }

    // Slim overlay row in full screen when margins are too narrow for rails.
    // Both the handle and the row live at the top edge so they never cover the PC taskbar.
    if (showOverlayControls) {
        if (!overlayVisible && !touchExplorationEnabled) {
            OverlayHandle(
                description = showControlsLabel,
                onClick = onBumpOverlay,
                insets = safeDrawing,
                modifier = Modifier.align(Alignment.TopCenter).palmGuard(state.pen, penTaken),
            )
        }
        // Leave room for the fixed corner buttons on a customized screen.
        val endPadding = when {
            !customFullscreen -> 16.dp
            hiddenActions.isEmpty() -> 54.dp
            else -> 96.dp
        }
        AnimatedVisibility(
            visible = overlayVisible,
            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
            modifier = Modifier
                .align(Alignment.TopCenter)
                .then(if (customFullscreen) cornerInsets else Modifier)
                .padding(start = 16.dp, end = endPadding, top = 10.dp, bottom = 10.dp),
        ) {
            Surface(
                shape = RoundedCornerShape(24.dp),
                color = Color(0xCC14161B),
                contentColor = Color.White,
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.16f)),
            ) {
                Row(
                    modifier = Modifier
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 10.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    for (id in overlayActions) key(id) {
                        val button = buttons.getValue(id)
                        OverlayKey(button, showIcon = id is ScreenAction.Deck) {
                            onBumpOverlay()
                            button.onClick()
                        }
                    }
                    if (!customFullscreen) {
                        IconButton(
                            onClick = onHideOverlay,
                            colors = IconButtonDefaults.iconButtonColors(
                                containerColor = Color.White.copy(alpha = 0.12f),
                                contentColor = Color.White,
                            ),
                            modifier = Modifier
                                .size(34.dp)
                                .semantics { contentDescription = hideControlsLabel },
                        ) {
                            Icon(
                                painter = painterResource(NectarIcons.VisibilityOff),
                                contentDescription = null,
                                tint = Color.White,
                                modifier = Modifier.size(NectarIconSize.Sm),
                            )
                        }
                        IconButton(
                            onClick = onExitFullScreen,
                            colors = IconButtonDefaults.iconButtonColors(
                                containerColor = Color.White.copy(alpha = 0.12f),
                                contentColor = Color.White,
                            ),
                            modifier = Modifier
                                .size(34.dp)
                                .semantics { contentDescription = exitFullScreenLabel },
                        ) {
                            ExpandCollapseIcon(isFullScreen = true)
                        }
                    }
                }
            }
        }
    }
}

/**
 * An app window's or the webcam's full-screen controls, at the right edge:
 * zoom, stream quality (not for the webcam) and leave full screen. In the
 * margin beside the picture when there's room, else floating over it while
 * the overlay shows.
 */
@Composable
internal fun BoxScope.AppFullScreenControls(
    appHasSideControls: Boolean,
    overlayVisible: Boolean,
    captureFailed: Boolean,
    camera: Boolean,
    reducedMotion: Boolean,
    appRailWidth: Dp,
    appZoomEnabled: Boolean,
    qualityButton: ViewerButton,
    exitFullScreenLabel: String,
    safeDrawing: WindowInsets,
    pen: PenTracker,
    penTaken: () -> Boolean,
    onToggleAppZoom: () -> Unit,
    onBumpOverlay: () -> Unit,
    onStreamQuality: () -> Unit,
    onExitFullScreen: () -> Unit,
) {
    val appZoomLabel = stringResource(R.string.pc_mirror_zoom)
    val floating = !appHasSideControls
    AnimatedVisibility(
        visible = appHasSideControls || overlayVisible || captureFailed,
        enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
        exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
        modifier = Modifier.align(AbsoluteAlignment.CenterRight)
            .windowInsetsPadding(safeDrawing.only(WindowInsetsSides.Right + WindowInsetsSides.Vertical)),
    ) {
        FullScreenRail(
            width = if (floating) COMPACT_APP_RAIL_WIDTH else appRailWidth,
            tiles = if (captureFailed) 1 else if (camera) 2 else 3,
            modifier = Modifier.palmGuard(pen, penTaken),
        ) { height ->
            if (!captureFailed) {
                RailTile(
                    height,
                    selected = appZoomEnabled,
                    description = appZoomLabel,
                    emphasizeSelection = true,
                    floating = floating,
                    onClick = onToggleAppZoom,
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        ZoomInIcon()
                        Text(
                            appZoomLabel,
                            style = MaterialTheme.typography.labelSmall,
                            maxLines = 1,
                            autoSize = TextAutoSize.StepBased(minFontSize = 8.sp, maxFontSize = 11.sp),
                        )
                    }
                }
                if (!camera) {
                    RailButton(qualityButton, height, floating = floating) {
                        onBumpOverlay()
                        onStreamQuality()
                    }
                }
            }
            RailTile(
                height,
                selected = false,
                description = exitFullScreenLabel,
                floating = floating,
                onClick = onExitFullScreen,
            ) {
                ExpandCollapseIcon(isFullScreen = true)
            }
        }
    }
}
