// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import android.os.SystemClock
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateCentroidSize
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.unit.dp
import app.nectarlink.android.core.Core
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PenContact
import app.nectarlink.core.PenSample
import app.nectarlink.core.TouchPhase
import kotlin.math.abs
import kotlin.math.hypot

/**
 * How long a touch waits before pressing on the PC, so a second finger landing
 * (to zoom or scroll) doesn't click first. Moving sooner presses at once.
 */
private const val PRESS_HOLD_MS = 90L

/**
 * Every pointer gesture on the PC viewer's picture, in the order they see a
 * touch: a tap that shows an app's hidden full-screen controls, the stylus
 * as the PC's pen, then the fingers. The fingers pinch-zoom an app window
 * ([viewOnly], when [appZoomEnabled]), only tap while [watch]ing, drive Mouse
 * mode's pointer when [mouseActive], and otherwise touch the PC directly
 * ([touchGestures]).
 *
 * Each gesture starts over only when its keys change; the lambdas are read
 * as the touch goes, so they always see the view's latest state.
 */
internal fun Modifier.pcMirrorPointerGestures(
    state: PcMirrorViewState,
    pcId: String,
    core: Core,
    attempt: Any,
    viewOnly: String?,
    watch: String?,
    mouseActive: Boolean,
    mouseSensitivity: Float,
    appZoomEnabled: Boolean,
    appFullScreen: Boolean,
    appHasSideControls: Boolean,
    penTaken: Boolean,
    aspect: () -> Float,
    // In full screen a zoom may cover the black beside the picture, up to the viewer's edges.
    zoomSpills: () -> Boolean,
    canZoom: () -> Boolean,
    canSendInput: () -> Boolean,
    penTakenNow: () -> Boolean,
    adjustPen: (PenSample) -> PenSample,
    isFullScreen: () -> Boolean,
    onBumpOverlay: () -> Unit,
    onTap: () -> Unit,
    onStatus: (Core.RemoteAccess) -> Unit,
    onHoldHaptic: () -> Unit,
    onDoubleTapFullScreen: () -> Unit,
): Modifier = this
    .pointerInput(appFullScreen, appHasSideControls) {
        if (appFullScreen && !appHasSideControls) {
            detectTapGestures { onBumpOverlay() }
        }
    }
    .then(if (penTaken) Modifier.pointerHoverIcon(HIDDEN_PEN_POINTER) else Modifier)
    .pointerInput(pcId, penTaken) {
        if (!penTaken) return@pointerInput
        penInput(
            pen = state.pen,
            aspect = aspect,
            zoom = { state.zoom },
            canSend = canSendInput,
            zoomSpills = zoomSpills,
            adjust = adjustPen,
            send = { core.sendPcMirrorPen(pcId, it) },
            onNear = { state.penNear = it },
            onSample = { sample ->
                if (sample != null) state.penMark = sample
                state.penHovering = sample?.contact == PenContact.HOVER
            },
        )
    }
    .pointerInput(pcId, attempt, viewOnly, watch, mouseActive, mouseSensitivity, appZoomEnabled) {
        if (viewOnly != null) {
            if (appZoomEnabled) {
                detectTransformGestures { centroid, pan, factor, _ ->
                    if (canZoom()) {
                        val cw = size.width.toFloat()
                        val ch = size.height.toFloat()
                        val viewport = PcMirrorMath.computeVideoViewport(cw, ch, aspect())
                        state.zoom = PcMirrorMath.pinch(
                            state.zoom, viewport, centroid.x, centroid.y, factor, pan.x, pan.y,
                            bounds = PcMirrorMath.zoomBounds(cw, ch, viewport, zoomSpills()),
                        )
                    }
                }
            }
            return@pointerInput
        }
        if (watch != null) {
            // Watching: nothing goes to the PC.
            detectTapGestures(onTap = { onTap() })
            return@pointerInput
        }
        if (mouseActive) {
            mouseGestures(
                pcId = pcId,
                core = core,
                sensitivity = mouseSensitivity,
                aspect = aspect,
                zoomSpills = zoomSpills,
                getZoom = { state.zoom },
                setZoom = { state.zoom = it },
                getPointer = { state.pointerPos },
                setPointer = { state.pointerPos = it },
                onHoldingChange = { state.mouseHolding = it },
                onHoldHaptic = onHoldHaptic,
                onDismissHint = { state.showMouseHint = false },
                onStatus = onStatus,
                inputBlocked = { !canSendInput() },
                swipe = state.swipe,
                pressRef = state.pressRef,
                pen = state.pen,
                penTaken = penTakenNow,
                penSession = { penTakenNow() && state.penInUse },
            )
            return@pointerInput
        }
        touchGestures(
            pcId = pcId,
            core = core,
            state = state,
            aspect = aspect,
            zoomSpills = zoomSpills,
            canSendInput = canSendInput,
            penTaken = penTakenNow,
            isFullScreen = isFullScreen,
            onDoubleTapFullScreen = onDoubleTapFullScreen,
        )
    }

/**
 * Touch mode: fingers on the picture touch the PC where they land.
 *
 * - A touch presses after [PRESS_HOLD_MS], or at once when it moves past the
 *   touch slop; it releases when the finger lifts.
 * - Two fingers scroll, or pinch-zoom the picture (never the PC); a quick
 *   two-finger tap right-clicks where it lands.
 * - Three fingers sideways switch the PC's screen; nothing goes to the PC.
 * - A double tap shows a zoomed picture whole again, or else goes full
 *   screen ([onDoubleTapFullScreen]) when it isn't already.
 * - A pen near the screen ([PcMirrorViewState.pen]) takes the touch as its palm.
 */
internal suspend fun PointerInputScope.touchGestures(
    pcId: String,
    core: Core,
    state: PcMirrorViewState,
    aspect: () -> Float,
    zoomSpills: () -> Boolean,
    canSendInput: () -> Boolean,
    penTaken: () -> Boolean,
    isFullScreen: () -> Boolean,
    onDoubleTapFullScreen: () -> Unit,
) {
    val pen = state.pen
    val swipe = state.swipe
    val pressRef = state.pressRef
    val tapSlop = viewConfiguration.touchSlop
    val scrollStepPx = 16.dp.toPx().coerceAtLeast(1f)
    val tapTimeoutMs = 280L
    val doubleTapWindowMs = 300L
    var lastTapUpTimeMs = 0L
    var lastTapPos = Offset.Zero

    awaitEachGesture {
        val cw = size.width.toFloat().coerceAtLeast(1f)
        val ch = size.height.toFloat().coerceAtLeast(1f)
        val viewport = PcMirrorMath.computeVideoViewport(cw, ch, aspect())
        val bounds = PcMirrorMath.zoomBounds(cw, ch, viewport, zoomSpills())

        // The PC's point under a finger, through the zoom.
        fun pcPoint(at: Offset): Pair<Float, Float>? {
            val (x, y) = PcMirrorMath.unzoom(at.x, at.y, viewport, state.zoom)
            return PcMirrorMath.mapTouchToNormalized(x, y, viewport, clampOutside = true)
        }

        val first = awaitFirstDown(requireUnconsumed = false)
        if (pen.ownsTouch(first, penTaken(), SystemClock.uptimeMillis())) {
            return@awaitEachGesture
        }
        val downTime = System.currentTimeMillis()
        val downPos = first.position
        // A touch on the black bars beside the picture doesn't click its edge.
        // Zoomed in full screen, the picture covers them where it's drawn.
        val initialMapped = if (
            canSendInput() &&
            PcMirrorMath.touchesPicture(downPos.x, downPos.y, viewport, state.zoom, bounds)
        ) {
            pcPoint(downPos)
        } else null
        val touchStartedInVideo = initialMapped != null
        var lastX = initialMapped?.first ?: 0.5f
        var lastY = initialMapped?.second ?: 0.5f
        if (touchStartedInVideo) {
            state.lastTouchPos = PointerPos(lastX, lastY)
        }
        var twoFingerGesture = false
        var didTwoFingerScroll = false
        var didPinch = false
        var maxPointers = 1
        var totalMoved = 0f
        var scrollAccumX = 0f
        var scrollAccumY = 0f
        // Two fingers: undecided until they spread or close (zoom) or
        // move together (scroll) past the touch slop.
        var twoFingerKind = TwoFingerKind.Undecided
        val twoFingerStart = TwoFingerStart()
        // Three fingers landing together: sideways switches the PC's
        // screen, anything else does nothing on the PC.
        var threeFinger: ThreeFingerKind? = null
        var thirdFingerLate = false
        var oneFingerDrag = false
        var penTookOver = false
        var swipeMoved = Offset.Zero
        var swipeBegun = false
        val swipeVelocity = VelocityTracker()

        // The press waits a moment, so a second finger landing to zoom or
        // scroll never clicks the PC first. Moving or holding sends it.
        // While a switch waits for the new screen, nothing goes to the PC.
        val press = PcPress(
            switching = { !canSendInput() },
            onDown = {
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, lastX, lastY))
            },
            onUp = {
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, lastX, lastY))
            },
        )
        pressRef.press = press
        fun sendDown() {
            if (touchStartedInVideo) press.press()
        }

        try {
            while (true) {
                val holding = touchStartedInVideo && !press.down && !twoFingerGesture && press.live()
                val event = if (holding) {
                    val waited = System.currentTimeMillis() - downTime
                    withTimeoutOrNull((PRESS_HOLD_MS - waited).coerceAtLeast(1L)) { awaitPointerEvent() }
                } else {
                    awaitPointerEvent()
                }
                if (event == null) {
                    sendDown()
                    continue
                }
                if (pen.blocksFingers(SystemClock.uptimeMillis())) {
                    // The pen came near: this touch was the palm under it.
                    penTookOver = true
                    break
                }
                val changes = event.changes
                var pressedCount = 0
                var primaryChange: PointerInputChange? = null
                for (i in 0 until changes.size) {
                    val c = changes[i]
                    if (c.pressed) {
                        if (primaryChange == null) primaryChange = c
                        pressedCount++
                    }
                }
                if (pressedCount > maxPointers) {
                    maxPointers = pressedCount
                }
                if (threeFinger == null && !thirdFingerLate && pressedCount >= 3) {
                    val sinceFirst = changes[0].uptimeMillis - first.uptimeMillis
                    val counts = ScreenSwipeMath.thirdFingerCounts(
                        elapsedMs = sinceFirst,
                        twoFingerUndecided = twoFingerKind == TwoFingerKind.Undecided,
                        dragStarted = oneFingerDrag,
                    )
                    if (counts) {
                        threeFinger = ThreeFingerKind.Undecided
                        if (!twoFingerGesture) {
                            twoFingerGesture = true
                            // A press held on the PC lets go first.
                            press.release()
                        }
                    } else {
                        thirdFingerLate = true
                    }
                }
                if (threeFinger != null) {
                    // Nothing goes to the PC. Sideways moves the pages when
                    // the PC has another screen to show.
                    if (pressedCount == 0) {
                        if (swipeBegun) swipe.end(swipeVelocity.calculateVelocity().x)
                        break
                    }
                    val step = event.sharedMove()
                    swipeMoved += step
                    swipeVelocity.addPosition(changes[0].uptimeMillis, swipeMoved)
                    if (threeFinger == ThreeFingerKind.Undecided) {
                        threeFinger = ScreenSwipeMath.lock(swipeMoved.x, swipeMoved.y, tapSlop)
                        if (threeFinger == ThreeFingerKind.Sideways) {
                            swipeBegun = swipe.begin()
                            // The pages catch up with the fingers.
                            if (swipeBegun) swipe.drag(swipeMoved.x)
                        }
                    } else if (swipeBegun) {
                        swipe.drag(step.x)
                    }
                    for (i in 0 until changes.size) {
                        changes[i].consume()
                    }
                    continue
                }
                if (pressedCount == 0 || primaryChange == null) {
                    if (!twoFingerGesture) {
                        sendDown()
                        press.release()
                    }
                    break
                }
                if (pressedCount >= 2) {
                    if (!twoFingerGesture) {
                        twoFingerGesture = true
                        // Only a press already sent (a drag) needs letting go.
                        press.release()
                    }
                    if (twoFingerKind == TwoFingerKind.Undecided) {
                        val spread = event.calculateCentroidSize()
                        val centroid = event.calculateCentroid()
                        // Drawing zoomed in, two fingers move the view, not the canvas.
                        twoFingerKind = twoFingerStart.kind(
                            steadyFingers = event.steadyFingers(),
                            spread = spread,
                            centroidX = centroid.x,
                            centroidY = centroid.y,
                            slop = tapSlop,
                            viewOnly = state.zoom.zoomed && penTaken() && state.penInUse,
                        )
                    }
                    when (twoFingerKind) {
                        TwoFingerKind.Zoom -> {
                            val centroid = event.calculateCentroid()
                            val pan = event.calculatePan()
                            // The new screen opens whole, not zoomed behind its card.
                            if (centroid.isSpecified && !swipe.awaitingFrame) {
                                didPinch = true
                                state.zoom = PcMirrorMath.pinch(
                                    zoom = state.zoom,
                                    viewport = viewport,
                                    focusX = centroid.x - pan.x,
                                    focusY = centroid.y - pan.y,
                                    factor = event.calculateZoom(),
                                    panX = pan.x,
                                    panY = pan.y,
                                    bounds = bounds,
                                )
                            }
                        }
                        TwoFingerKind.Scroll -> {
                            val prev = primaryChange.previousPosition
                            val cur = primaryChange.position
                            val d = primaryChange.positionChange()
                            totalMoved += hypot(d.x, d.y)
                            scrollAccumY += (prev.y - cur.y) / scrollStepPx
                            scrollAccumX += (cur.x - prev.x) / scrollStepPx
                            if (abs(scrollAccumX) > 0.05f || abs(scrollAccumY) > 0.05f) {
                                didTwoFingerScroll = true
                                val sendDx = scrollAccumX.coerceIn(-10f, 10f)
                                val sendDy = scrollAccumY.coerceIn(-10f, 10f)
                                scrollAccumX = 0f
                                scrollAccumY = 0f
                                if (press.live()) {
                                    core.sendPcMirrorInput(
                                        pcId,
                                        MirrorInputEvent.Scroll(lastX, lastY, sendDx, sendDy),
                                    )
                                }
                            }
                        }
                        TwoFingerKind.Undecided -> Unit
                    }
                    for (i in 0 until changes.size) {
                        changes[i].consume()
                    }
                } else if (!twoFingerGesture && touchStartedInVideo) {
                    val cur = primaryChange.position
                    val d = primaryChange.positionChange()
                    totalMoved += hypot(d.x, d.y)
                    // A drag starts where the finger went down.
                    if (totalMoved > tapSlop) {
                        sendDown()
                        oneFingerDrag = true
                    }
                    val mapped = if (press.held && press.live()) pcPoint(cur) else null
                    if (mapped != null) {
                        val (nx, ny) = mapped
                        if (abs(nx - lastX) > 0.002f || abs(ny - lastY) > 0.002f) {
                            lastX = nx
                            lastY = ny
                            state.lastTouchPos = PointerPos(lastX, lastY)
                            core.sendPcMirrorInput(
                                pcId,
                                MirrorInputEvent.Touch(TouchPhase.MOVE, lastX, lastY),
                            )
                        }
                    }
                    for (i in 0 until changes.size) {
                        changes[i].consume()
                    }
                }
            }
        } finally {
            // The gesture stopped short (the view went, or its mode changed).
            press.release()
            if (swipeBegun) swipe.abandon()
            if (pressRef.press === press) pressRef.press = null
        }
        if (penTookOver) return@awaitEachGesture

        val upTime = System.currentTimeMillis()
        val elapsed = upTime - downTime
        if (twoFingerGesture && maxPointers == 2 && !didTwoFingerScroll && !didPinch &&
            elapsed <= tapTimeoutMs && touchStartedInVideo
        ) {
            // A quick tap with two fingers, not three, right-clicks where it lands.
            if (press.live()) {
                core.sendPcMirrorInput(
                    pcId,
                    MirrorInputEvent.Touch(TouchPhase.MOVE, lastX, lastY),
                )
                core.remoteButton(pcId, "right", "click")
            }
            lastTapUpTimeMs = 0L
        } else if (maxPointers == 1 && elapsed <= tapTimeoutMs && totalMoved <= tapSlop * 1.5f) {
            val isDoubleTap =
                (upTime - lastTapUpTimeMs) <= doubleTapWindowMs &&
                    hypot(downPos.x - lastTapPos.x, downPos.y - lastTapPos.y) <= tapSlop * 3f
            if (isDoubleTap && state.zoom.zoomed) {
                // Zoomed in, a double tap shows the whole screen again.
                lastTapUpTimeMs = 0L
                state.zoom = PcZoom()
            } else if (isDoubleTap && !isFullScreen()) {
                lastTapUpTimeMs = 0L
                onDoubleTapFullScreen()
            } else {
                lastTapUpTimeMs = upTime
                lastTapPos = downPos
            }
        } else {
            lastTapUpTimeMs = 0L
        }
    }
}
