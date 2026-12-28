// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.os.SystemClock
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.positionChange
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.remote.pages.Act
import app.nectarlink.android.ui.remote.pages.Actions
import app.nectarlink.android.ui.remote.pages.Moves
import app.nectarlink.android.ui.remote.pages.PadGesture
import kotlin.math.abs
import kotlin.math.hypot

/** Movement in reference-density pixels, so a swipe moves the pointer the same on every phone. */
internal const val TOUCHPAD_REFERENCE_DENSITY = 2.625f

/** How far (reference px) three or four fingers travel before a swipe counts. */
private const val SWIPE_PX = 60f
/** How far three fingers travel sideways to move the app switcher one app on. */
private const val SWITCHER_STEP_PX = 90f
/** How much two fingers spread or close (reference px) for one zoom step. */
private const val ZOOM_STEP_PX = 40f
/** How far (reference px) fingers go before the wheel turns. */
private const val SCROLL_STEP_PX = 18f

/** How long a finger holds still for [PadGesture.HOLD]. */
private const val HOLD_STILL_MS = 500L

/** How far (reference px) a swipe goes for one arrow key. */
private const val ARROW_STEP_PX = 90f

/** What the pad does with fingers, apart from moving and scrolling. */
internal class PadFingers(
    /** What one finger moves. */
    val moves: Moves = Moves.POINTER,
    /** The gestures that do something else than they come with. */
    val changed: Map<PadGesture, Act> = emptyMap(),
    /** Pinches and three or four fingers mean something; without, they scroll. */
    val many: Boolean = false,
    /** The PC opens its app switcher for three fingers sideways, and keeps it open until they lift. */
    val switcher: Boolean = false,
    val onGesture: (PadGesture) -> Unit,
    /** A step with the finger moving the arrows: right, down, left or up. */
    val onArrow: (String) -> Unit = {},
) {
    /** Tap, then drag, holds the left button: only while a tap is a left click. */
    val tapDrags: Boolean get() = moves == Moves.POINTER && PadGesture.TAP !in changed

    /** Whether a pinch goes on doing it as the fingers go on, as a zoom does. */
    fun goesOn(gesture: PadGesture): Boolean = Actions.of(changed[gesture] ?: gesture.standard)?.repeats == true
}

/**
 * A laptop touchpad over this area: one finger moves the PC's pointer, a tap
 * clicks, tap then drag holds the button, two fingers scroll and a two-finger
 * tap right-clicks. With [PadFingers.many] (the PC offers `input.gestures`) it
 * does what a Windows precision touchpad does too: two fingers pinch to zoom;
 * three fingers up open Task View, down show the desktop, sideways go through
 * the app switcher (the app picked comes up when they lift) and a three-finger
 * tap opens Search; four fingers up and down do the same, sideways switch
 * virtual desktops, and a four-finger tap opens notifications. Any of these can
 * do something else ([PadFingers.changed]). [onTouch] follows the finger (null
 * once it lifts), [onDragging] says when the button is held.
 */
internal suspend fun PointerInputScope.touchpadGestures(
    pcId: String,
    core: Core,
    sensitivity: Float,
    onStatus: (Core.RemoteAccess) -> Unit,
    onTouch: (Offset?) -> Unit = {},
    onDragging: (Boolean) -> Unit = {},
    fingers: PadFingers,
) {
    val gestures = fingers.many
    val tapSlop = viewConfiguration.touchSlop
    val toReference = TOUCHPAD_REFERENCE_DENSITY / density
    val tapTimeoutMs = 240L
    val doubleTapWindowMs = 260L
    var lastSingleTapTime = 0L

    awaitEachGesture {
        val firstDown = awaitFirstDown(requireUnconsumed = false)
        val downTime = SystemClock.uptimeMillis()
        var maxPointers = 1
        var totalMoved = 0f
        var scrollAccumX = 0f
        var scrollAccumY = 0f
        var isDragHold = fingers.tapDrags && (downTime - lastSingleTapTime) <= doubleTapWindowMs
        var dragStarted = false
        val ballistics = TouchpadBallistics()
        // Two fingers: scroll, or pinch once they spread or close.
        var pinching = false
        var twoDecided = false
        var spreadAtStart = -1f
        var lastSpread = -1f
        var zoomAccum = 0f
        var twoMoved = 0f
        // Three or four fingers: one swipe each, or the app switcher.
        var multiDx = 0f
        var multiDy = 0f
        var swiped = false
        var switcherOpen = false
        var switcherAccum = 0f
        var pinched = false
        // One finger: held still, or steps of the arrow keys.
        var heldStill = false
        var arrowX = 0f
        var arrowY = 0f
        val switcher = { name: String -> core.remoteGesture(pcId, name, onStatus) }
        // One that goes on does it again; any other once for each pinch.
        val zoom = { gesture: PadGesture ->
            if (!pinched || fingers.goesOn(gesture)) fingers.onGesture(gesture)
            pinched = true
        }

        onTouch(firstDown.position)

        // A drag holds the PC's left button: if the gesture is cancelled midway (the
        // screen goes away, the sensitivity changes), let go of it, or it stays held.
        try {
            while (true) {
                val waitsStill = !heldStill && PadGesture.HOLD in fingers.changed && maxPointers == 1 && totalMoved <= tapSlop
                val event = if (waitsStill) {
                    val left = HOLD_STILL_MS - (SystemClock.uptimeMillis() - downTime)
                    val moved = withTimeoutOrNull(left.coerceAtLeast(1)) { awaitPointerEvent() }
                    if (moved != null) {
                        moved
                    } else {
                        heldStill = true
                        fingers.onGesture(PadGesture.HOLD)
                        awaitPointerEvent()
                    }
                } else {
                    awaitPointerEvent()
                }
                val changes = event.changes
                var pressedCount = 0
                var firstPressed: PointerInputChange? = null
                for (i in 0 until changes.size) {
                    val c = changes[i]
                    if (c.pressed) {
                        if (firstPressed == null) firstPressed = c
                        pressedCount++
                    }
                }
                if (pressedCount == 0 || firstPressed == null) break

                if (pressedCount > maxPointers) {
                    maxPointers = pressedCount
                    if (dragStarted) {
                        core.remoteButton(pcId, "left", "up", onStatus)
                        dragStarted = false
                        onDragging(false)
                    }
                    isDragHold = false
                }

                if (pressedCount == 1 && maxPointers == 1) {
                    val change = firstPressed
                    onTouch(change.position)
                    val delta = change.positionChange()
                    val dist = hypot(delta.x, delta.y)
                    totalMoved += dist

                    if (isDragHold && !dragStarted && totalMoved > tapSlop * 0.6f) {
                        dragStarted = true
                        onDragging(true)
                        core.remoteButton(pcId, "left", "down", onStatus)
                    }

                    if (dist > 0f && fingers.moves == Moves.PAGE) {
                        scrollAccumX += delta.x * toReference
                        scrollAccumY += delta.y * toReference
                        if (abs(scrollAccumX) >= SCROLL_STEP_PX || abs(scrollAccumY) >= SCROLL_STEP_PX) {
                            core.remoteScroll(pcId, -(scrollAccumX / 48f), -(scrollAccumY / 36f), fast = true)
                            scrollAccumX = 0f
                            scrollAccumY = 0f
                        }
                        change.consume()
                    } else if (dist > 0f && fingers.moves == Moves.ARROWS) {
                        arrowX += delta.x * toReference
                        arrowY += delta.y * toReference
                        while (abs(arrowX) >= ARROW_STEP_PX || abs(arrowY) >= ARROW_STEP_PX) {
                            if (abs(arrowX) > abs(arrowY)) {
                                fingers.onArrow(if (arrowX > 0) "right" else "left")
                                arrowX -= if (arrowX > 0) ARROW_STEP_PX else -ARROW_STEP_PX
                                arrowY = 0f
                            } else {
                                fingers.onArrow(if (arrowY > 0) "down" else "up")
                                arrowY -= if (arrowY > 0) ARROW_STEP_PX else -ARROW_STEP_PX
                                arrowX = 0f
                            }
                        }
                        change.consume()
                    } else if (dist > 0f) {
                        val dtMs = change.uptimeMillis - change.previousUptimeMillis
                        val gain = ballistics.gain(dist * toReference, dtMs)
                        core.remoteMove(
                            pcId,
                            delta.x * toReference * gain * sensitivity,
                            delta.y * toReference * gain * sensitivity,
                        )
                        change.consume()
                    }
                } else if (pressedCount >= 2) {
                    onTouch(firstPressed.position)
                    var avgDx = 0f
                    var avgDy = 0f
                    var cx = 0f
                    var cy = 0f
                    for (i in 0 until changes.size) {
                        val c = changes[i]
                        if (c.pressed) {
                            val d = c.positionChange()
                            avgDx += d.x
                            avgDy += d.y
                            cx += c.position.x
                            cy += c.position.y
                            c.consume()
                        }
                    }
                    avgDx /= pressedCount
                    avgDy /= pressedCount
                    cx /= pressedCount
                    cy /= pressedCount
                    totalMoved += hypot(avgDx, avgDy)

                    if (gestures && maxPointers >= 3) {
                        // Three or four fingers never scroll.
                        multiDx += avgDx * toReference
                        multiDy += avgDy * toReference
                        if (switcherOpen) {
                            switcherAccum += avgDx * toReference
                            while (switcherAccum >= SWITCHER_STEP_PX) {
                                switcher("switcher_next")
                                switcherAccum -= SWITCHER_STEP_PX
                            }
                            while (switcherAccum <= -SWITCHER_STEP_PX) {
                                switcher("switcher_previous")
                                switcherAccum += SWITCHER_STEP_PX
                            }
                        } else if (!swiped) {
                            if (abs(multiDy) >= SWIPE_PX && abs(multiDy) > abs(multiDx)) {
                                val four = maxPointers >= 4
                                fingers.onGesture(
                                    when {
                                        multiDy < 0 -> if (four) PadGesture.UP_4 else PadGesture.UP_3
                                        else -> if (four) PadGesture.DOWN_4 else PadGesture.DOWN_3
                                    },
                                )
                                swiped = true
                            } else if (abs(multiDx) >= SWIPE_PX) {
                                if (maxPointers >= 4) {
                                    // The desktops follow the fingers, as on a touchpad.
                                    fingers.onGesture(if (multiDx < 0) PadGesture.LEFT_4 else PadGesture.RIGHT_4)
                                    swiped = true
                                } else if (!fingers.switcher) {
                                    fingers.onGesture(if (multiDx < 0) PadGesture.LEFT_3 else PadGesture.RIGHT_3)
                                    swiped = true
                                } else {
                                    switcher(if (multiDx > 0) "switcher_next" else "switcher_previous")
                                    switcherOpen = true
                                    switcherAccum = 0f
                                }
                            }
                        }
                        continue
                    }

                    if (gestures && pressedCount == 2) {
                        var spread = 0f
                        for (i in 0 until changes.size) {
                            val c = changes[i]
                            if (c.pressed) spread += hypot(c.position.x - cx, c.position.y - cy)
                        }
                        spread = spread / pressedCount * toReference
                        if (spreadAtStart < 0f) {
                            spreadAtStart = spread
                            lastSpread = spread
                        }
                        twoMoved += hypot(avgDx, avgDy) * toReference
                        if (!twoDecided) {
                            if (abs(spread - spreadAtStart) > tapSlop * toReference * 1.5f) {
                                pinching = true
                                twoDecided = true
                            } else if (twoMoved > tapSlop * toReference) {
                                twoDecided = true
                            }
                        }
                        if (pinching) {
                            zoomAccum += spread - lastSpread
                            lastSpread = spread
                            while (zoomAccum >= ZOOM_STEP_PX) {
                                zoom(PadGesture.SPREAD)
                                zoomAccum -= ZOOM_STEP_PX
                            }
                            while (zoomAccum <= -ZOOM_STEP_PX) {
                                zoom(PadGesture.PINCH)
                                zoomAccum += ZOOM_STEP_PX
                            }
                            continue
                        }
                        lastSpread = spread
                        if (!twoDecided) continue
                    }

                    scrollAccumX += avgDx * toReference
                    scrollAccumY += avgDy * toReference
                    if (abs(scrollAccumX) >= SCROLL_STEP_PX || abs(scrollAccumY) >= SCROLL_STEP_PX) {
                        val notchesX = -(scrollAccumX / 48f)
                        val notchesY = -(scrollAccumY / 36f)
                        scrollAccumX = 0f
                        scrollAccumY = 0f
                        core.remoteScroll(pcId, notchesX, notchesY, fast = true)
                    }
                }
            }
        } catch (e: kotlinx.coroutines.CancellationException) {
            if (dragStarted) {
                core.remoteButton(pcId, "left", "up", onStatus)
                onDragging(false)
            }
            if (switcherOpen) switcher("switcher_done")
            onTouch(null)
            throw e
        }

        onTouch(null)
        if (switcherOpen) switcher("switcher_done")
        val elapsed = SystemClock.uptimeMillis() - downTime
        if (dragStarted) {
            core.remoteButton(pcId, "left", "up", onStatus)
            onDragging(false)
            lastSingleTapTime = 0L
        } else if (!heldStill && elapsed <= tapTimeoutMs && totalMoved <= tapSlop * 1.5f) {
            if (maxPointers == 1) {
                lastSingleTapTime = SystemClock.uptimeMillis()
                fingers.onGesture(PadGesture.TAP)
            } else if (maxPointers == 2) {
                lastSingleTapTime = 0L
                fingers.onGesture(PadGesture.TAP_2)
            } else if (gestures && maxPointers == 3) {
                lastSingleTapTime = 0L
                fingers.onGesture(PadGesture.TAP_3)
            } else if (gestures && maxPointers >= 4) {
                lastSingleTapTime = 0L
                fingers.onGesture(PadGesture.TAP_4)
            }
        } else {
            lastSingleTapTime = 0L
        }
    }
}
