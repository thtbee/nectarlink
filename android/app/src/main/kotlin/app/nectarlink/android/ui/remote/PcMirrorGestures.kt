// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.os.SystemClock
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateCentroidSize
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import app.nectarlink.android.core.Core
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import kotlin.math.abs
import kotlin.math.hypot

/** What a two-finger touch on the PC's screen turns out to be. */
internal enum class TwoFingerKind { Undecided, Scroll, Zoom }

/**
 * What two fingers do once they spread by [spreadChange] or move by
 * [centroidMove] past [slop]: zoom the phone's view when they spread, else
 * scroll the PC. With [viewOnly] (drawing zoomed in with the pen), any move
 * pans and zooms the phone's view, never the PC's canvas.
 */
internal fun decideTwoFingerKind(spreadChange: Float, centroidMove: Float, slop: Float, viewOnly: Boolean): TwoFingerKind =
    when {
        spreadChange > slop -> TwoFingerKind.Zoom
        centroidMove > slop -> if (viewOnly) TwoFingerKind.Zoom else TwoFingerKind.Scroll
        else -> TwoFingerKind.Undecided
    }

/**
 * Where two fingers started, to tell a scroll from a pinch. Compose's centroid and spread
 * count only fingers that were already down, so on the event the second finger lands they
 * see one finger and a spread of 0: measured from there, any two-finger move reads as a
 * pinch and never scrolls the PC. The start is taken once [steadyFingers] (fingers down
 * since the last event) holds steady, and again whenever it changes.
 */
internal class TwoFingerStart {
    private var fingers = 0
    private var spread = 0f
    private var centroidX = 0f
    private var centroidY = 0f

    fun kind(
        steadyFingers: Int,
        spread: Float,
        centroidX: Float,
        centroidY: Float,
        slop: Float,
        viewOnly: Boolean,
    ): TwoFingerKind {
        if (steadyFingers < 2 || steadyFingers != fingers) {
            fingers = if (steadyFingers < 2) 0 else steadyFingers
            this.spread = spread
            this.centroidX = centroidX
            this.centroidY = centroidY
            return TwoFingerKind.Undecided
        }
        return decideTwoFingerKind(
            spreadChange = abs(spread - this.spread),
            centroidMove = hypot(centroidX - this.centroidX, centroidY - this.centroidY),
            slop = slop,
            viewOnly = viewOnly,
        )
    }
}

/** The fingers down since the last event: the ones Compose's centroid and spread count. */
internal fun PointerEvent.steadyFingers(): Int {
    var n = 0
    for (i in 0 until changes.size) {
        val c = changes[i]
        if (c.pressed && c.previousPressed) n++
    }
    return n
}

/**
 * Full-screen Mouse mode pointer handler:
 * - One finger drags the pointer relatively (scaled by visible width and speed, 16 ms throttle)
 *   and pans a zoomed picture to keep the pointer inside its middle 80%.
 * - Tap left-clicks at the pointer; double tap double-clicks.
 * - Hold still for 400 ms then drag holds the left button (haptic tick on hold start).
 * - Two fingers together scroll at the pointer; pinch zooms the picture (never the PC);
 *   two-finger quick tap syncs the pointer and right-clicks.
 * - Three fingers sideways switch screens, just as in Touch mode.
 */
internal suspend fun PointerInputScope.mouseGestures(
    pcId: String,
    core: Core,
    sensitivity: Float,
    aspect: () -> Float,
    zoomSpills: () -> Boolean,
    getZoom: () -> PcZoom,
    setZoom: (PcZoom) -> Unit,
    getPointer: () -> PointerPos,
    setPointer: (PointerPos) -> Unit,
    onHoldingChange: (Boolean) -> Unit,
    onHoldHaptic: () -> Unit,
    onDismissHint: () -> Unit,
    onStatus: (Core.RemoteAccess) -> Unit,
    inputBlocked: () -> Boolean,
    swipe: ScreenSwipeState,
    pressRef: PressRef,
    pen: PenTracker,
    penTaken: () -> Boolean,
    penSession: () -> Boolean,
) {
    val tapSlop = viewConfiguration.touchSlop
    val scrollStepPx = 16.dp.toPx().coerceAtLeast(1f)
    val tapTimeoutMs = 280L

    awaitEachGesture {
        val cw = size.width.toFloat().coerceAtLeast(1f)
        val ch = size.height.toFloat().coerceAtLeast(1f)
        val viewport = PcMirrorMath.computeVideoViewport(cw, ch, aspect())

        val first = awaitFirstDown(requireUnconsumed = false)
        if (pen.ownsTouch(first, penTaken(), SystemClock.uptimeMillis())) return@awaitEachGesture
        val downTime = SystemClock.uptimeMillis()
        var maxPointers = 1
        var penTookOver = false
        var totalMoved = 0f
        var movedPastSlop = false
        var holdDragging = false
        var twoFingerGesture = false
        var didTwoFingerScroll = false
        var didPinch = false
        var twoFingerKind = TwoFingerKind.Undecided
        val twoFingerStart = TwoFingerStart()
        var scrollAccumX = 0f
        var scrollAccumY = 0f
        var threeFinger: ThreeFingerKind? = null
        var thirdFingerLate = false
        var swipeMoved = Offset.Zero
        var swipeBegun = false
        val swipeVelocity = VelocityTracker()
        var lastMoveSentMs = 0L
        var pendingMove = false
        var lastFingerPos = first.position

        val press = PcPress(
            switching = inputBlocked,
            onDown = {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, p.x, p.y))
            },
            onUp = {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, p.x, p.y))
            },
        )
        pressRef.press = press

        fun flushMove(force: Boolean) {
            if (!pendingMove || !press.live()) return
            val now = SystemClock.uptimeMillis()
            if (force || MouseModeMath.shouldSendMove(now, lastMoveSentMs)) {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, p.x, p.y))
                lastMoveSentMs = now
                pendingMove = false
            }
        }

        fun beginHoldDrag() {
            holdDragging = true
            onHoldingChange(true)
            onHoldHaptic()
            onDismissHint()
            press.press()
        }

        try {
            while (true) {
                val waitingForHold = !movedPastSlop && !holdDragging && !twoFingerGesture &&
                    threeFinger == null && press.live()
                if (waitingForHold) {
                    val waited = SystemClock.uptimeMillis() - downTime
                    if (MouseModeMath.isHoldDragReady(waited, totalMoved, tapSlop)) {
                        beginHoldDrag()
                        continue
                    }
                }
                val event = if (waitingForHold) {
                    val waited = SystemClock.uptimeMillis() - downTime
                    val remaining = (MouseModeMath.HOLD_DRAG_MS - waited).coerceAtLeast(1L)
                    withTimeoutOrNull(remaining) { awaitPointerEvent() }
                } else {
                    awaitPointerEvent()
                }
                if (event == null) {
                    val waited = SystemClock.uptimeMillis() - downTime
                    if (MouseModeMath.isHoldDragReady(waited, totalMoved, tapSlop)) {
                        beginHoldDrag()
                    }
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
                        dragStarted = movedPastSlop || holdDragging,
                    )
                    if (counts) {
                        threeFinger = ThreeFingerKind.Undecided
                        if (!twoFingerGesture) {
                            twoFingerGesture = true
                            if (holdDragging) {
                                holdDragging = false
                                onHoldingChange(false)
                            }
                            press.release()
                        }
                    } else {
                        thirdFingerLate = true
                    }
                }

                if (threeFinger != null) {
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
                    if (pendingMove) flushMove(force = true)
                    if (holdDragging) {
                        press.release()
                    }
                    break
                }

                if (pressedCount >= 2) {
                    if (!twoFingerGesture) {
                        twoFingerGesture = true
                        if (pendingMove) flushMove(force = true)
                        if (holdDragging) {
                            holdDragging = false
                            onHoldingChange(false)
                        }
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
                            viewOnly = getZoom().zoomed && penSession(),
                        )
                    }
                    when (twoFingerKind) {
                        TwoFingerKind.Zoom -> {
                            val centroid = event.calculateCentroid()
                            val pan = event.calculatePan()
                            if (centroid.isSpecified && !swipe.awaitingFrame) {
                                didPinch = true
                                val bounds = PcMirrorMath.zoomBounds(cw, ch, viewport, zoomSpills())
                                val nextZoom = PcMirrorMath.pinch(
                                    zoom = getZoom(),
                                    viewport = viewport,
                                    focusX = centroid.x - pan.x,
                                    focusY = centroid.y - pan.y,
                                    factor = event.calculateZoom(),
                                    panX = pan.x,
                                    panY = pan.y,
                                    bounds = bounds,
                                )
                                setZoom(nextZoom)
                                val clamped = MouseModeMath.clampPointerToVisible(getPointer(), nextZoom, viewport, bounds)
                                if (clamped != getPointer()) {
                                    setPointer(clamped)
                                    pendingMove = true
                                    flushMove(force = false)
                                }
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
                                    val p = getPointer()
                                    core.sendPcMirrorInput(
                                        pcId,
                                        MirrorInputEvent.Scroll(p.x, p.y, sendDx, sendDy),
                                    )
                                }
                            }
                        }
                        TwoFingerKind.Undecided -> Unit
                    }
                    for (i in 0 until changes.size) {
                        changes[i].consume()
                    }
                } else if (!twoFingerGesture) {
                    val cur = primaryChange.position
                    val d = cur - lastFingerPos
                    lastFingerPos = cur
                    val dist = hypot(d.x, d.y)
                    totalMoved += dist

                    val justStartedMoving = !movedPastSlop && !holdDragging && totalMoved > tapSlop
                    if (justStartedMoving) {
                        movedPastSlop = true
                        onDismissHint()
                    } else if (!movedPastSlop && !holdDragging &&
                        MouseModeMath.isHoldDragReady(SystemClock.uptimeMillis() - downTime, totalMoved, tapSlop)
                    ) {
                        beginHoldDrag()
                    }

                    if ((movedPastSlop || holdDragging) && dist > 0f && press.live()) {
                        val moveDx = if (justStartedMoving) cur.x - first.position.x else d.x
                        val moveDy = if (justStartedMoving) cur.y - first.position.y else d.y
                        val curZoom = getZoom()
                        val nextPointer = MouseModeMath.movePointer(
                            pos = getPointer(),
                            dxPx = moveDx,
                            dyPx = moveDy,
                            viewportWidth = viewport.width,
                            viewportHeight = viewport.height,
                            zoomScale = curZoom.scale,
                            sensitivity = sensitivity,
                        )
                        setPointer(nextPointer)
                        val nextZoom = MouseModeMath.panToKeepPointer(
                            curZoom,
                            nextPointer,
                            viewport,
                            PcMirrorMath.zoomBounds(cw, ch, viewport, zoomSpills()),
                        )
                        if (nextZoom != curZoom) {
                            setZoom(nextZoom)
                        }
                        pendingMove = true
                        flushMove(force = false)
                    }
                    for (i in 0 until changes.size) {
                        changes[i].consume()
                    }
                }
            }
        } finally {
            if (holdDragging) {
                onHoldingChange(false)
            }
            press.release()
            if (swipeBegun) swipe.abandon()
            if (pressRef.press === press) pressRef.press = null
        }
        if (penTookOver) return@awaitEachGesture

        val elapsed = SystemClock.uptimeMillis() - downTime
        if (twoFingerGesture && maxPointers == 2 && !didTwoFingerScroll && !didPinch && elapsed <= tapTimeoutMs) {
            if (press.live()) {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, p.x, p.y))
                core.remoteButton(pcId, "right", "click", onStatus)
            }
        } else if (maxPointers == 1 && !holdDragging && !movedPastSlop && elapsed <= tapTimeoutMs) {
            if (press.live()) {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, p.x, p.y))
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, p.x, p.y))
            }
        }
    }
}
