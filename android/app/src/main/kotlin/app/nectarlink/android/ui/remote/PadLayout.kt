// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.IntSize
import kotlin.math.max
import kotlin.math.min

/** The pad grows with the screen up to these, in dp: then it's as large as thumbs can use. */
private const val MAX_UNIT = 426f
private const val MAX_WIDTH = 880f

/** The shoulder buttons' top edge is at most this far from the bottom, in dp, where a hand still reaches. */
private const val MAX_HEIGHT = 410f

/** Space the controls keep free along each edge, in pixels (a camera cut-out). */
internal data class PadInsets(
    val left: Float = 0f,
    val top: Float = 0f,
    val right: Float = 0f,
    val bottom: Float = 0f,
)

/**
 * Where each control sits, and the touches it takes, for a screen of [size] in pixels.
 *
 * Every place is measured from the side and the bottom edge its thumb comes from, never as a
 * share of a large screen, so a tablet's controls stay in reach, in portrait too: from Android 16
 * a large screen may not turn. On a phone in landscape the pad fills the screen. [insets] move the
 * controls only; touches count up to the edge. [scale] makes the controls larger or smaller around
 * the same places, within [SCALES].
 */
internal class PadLayout(
    size: IntSize,
    density: Float,
    insets: PadInsets = PadInsets(),
    scale: Float = 1f,
) {
    private val left = insets.left
    private val right = size.width - insets.right
    private val top = insets.top
    private val bottom = size.height - insets.bottom

    /** How far the pad reaches in from both sides together, and up from the bottom. */
    private val across = min(right - left, MAX_WIDTH * density)
    private val up = min(bottom - top, MAX_UNIT * density)
    private val unit = min(up, (right - left) * 0.5f) * scale.coerceIn(SCALES)

    /** A touch left of this is for the left stick, right of it for the right one. */
    val middle = (left + right) / 2f

    val stickRadius = unit * 0.15f
    val leftStick = Offset(left + across * 0.15f, bottom - up * 0.45f)
    val rightStick = Offset(right - across * 0.34f, bottom - up * 0.22f)

    /** How far a tap on a stick may stray, Android's own measure for a tap. */
    val tapSlop = 8f * density
    val dpad = Offset(left + across * 0.34f, bottom - up * 0.22f)
    val dpadRadius = unit * 0.15f
    val dpadReach = dpadRadius * 1.5f
    val face = Offset(right - across * 0.15f, bottom - up * 0.45f)
    val faceSpread = unit * 0.125f
    val faceRadius = unit * 0.07f
    val faceReach = faceSpread + faceRadius * 1.6f

    private val margin = 16f * density
    private val shoulderW = across * 0.14f * scale.coerceIn(SCALES)
    private val shoulderH = unit * 0.13f
    private val shoulderTop = max(top + margin, bottom - MAX_HEIGHT * density)
    val lt = Rect(Offset(left + margin, shoulderTop), Size(shoulderW, shoulderH))
    val lb = lt.translate(shoulderW + margin * 0.5f, 0f)
    val rt = Rect(Offset(right - margin - shoulderW, shoulderTop), Size(shoulderW, shoulderH))
    val rb = rt.translate(-shoulderW - margin * 0.5f, 0f)

    /**
     * The touches the shoulder buttons take: up to the screen's side and top (on a tablet a finger's
     * width above them), a little below, and no gap between the two. A finger that just misses one
     * would push a stick instead.
     */
    private val touchTop = if (shoulderTop > top + margin) shoulderTop - 48f * density else 0f
    private val touchBottom = lt.bottom + 12f * density
    val ltTouch = Rect(0f, touchTop, lt.right + margin * 0.25f, touchBottom)
    val lbTouch = Rect(ltTouch.right, touchTop, lb.right + margin * 0.5f, touchBottom)
    val rtTouch = Rect(rt.left - margin * 0.25f, touchTop, size.width.toFloat(), touchBottom)
    val rbTouch = Rect(rb.left - margin * 0.5f, touchTop, rtTouch.left, touchBottom)

    val back = Offset(left + across * 0.40f, bottom - up * 0.64f)
    val guide = Offset(middle, back.y)
    val start = Offset(right - across * 0.40f, back.y)
    val smallRadius = unit * 0.06f

    /** Up to halfway between two of them, so none takes the other's touches. */
    val smallReach = min(smallRadius * 1.5f, (guide.x - back.x) / 2f)

    /** Face buttons, in the Xbox places: Y up, A down, X left, B right. */
    val faces = listOf(
        PadSnapshot.Y to Offset(face.x, face.y - faceSpread),
        PadSnapshot.A to Offset(face.x, face.y + faceSpread),
        PadSnapshot.X to Offset(face.x - faceSpread, face.y),
        PadSnapshot.B to Offset(face.x + faceSpread, face.y),
    )

    fun inFaces(p: Offset) = (p - face).getDistance() <= faceReach
    fun nearestFace(p: Offset) = faces.minBy { (it.second - p).getDistance() }.first
    fun inDpad(p: Offset) = (p - dpad).getDistance() <= dpadReach

    /** A plain button under `p` (shoulders, triggers, Back, Home, Start), or null. */
    fun buttonAt(p: Offset): PadButton? = when {
        ltTouch.contains(p) -> PadButton.LeftTrigger
        rtTouch.contains(p) -> PadButton.RightTrigger
        lbTouch.contains(p) -> PadButton.Bit(PadSnapshot.LB)
        rbTouch.contains(p) -> PadButton.Bit(PadSnapshot.RB)
        (p - back).getDistance() <= smallReach -> PadButton.Bit(PadSnapshot.BACK)
        (p - guide).getDistance() <= smallReach -> PadButton.Bit(PadSnapshot.GUIDE)
        (p - start).getDistance() <= smallReach -> PadButton.Bit(PadSnapshot.START)
        else -> null
    }

    companion object {
        /** How much smaller or larger the controls can be without touching each other. */
        val SCALES = 0.8f..1.1f
    }
}

/** A control that is either pressed or not. */
internal sealed interface PadButton {
    data class Bit(val bit: Int) : PadButton
    data object LeftTrigger : PadButton
    data object RightTrigger : PadButton
}
