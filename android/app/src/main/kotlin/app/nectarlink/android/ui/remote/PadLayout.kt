// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntSize
import kotlin.math.min

/** Where each control sits for a screen of one size, in pixels. */
internal class PadLayout(size: IntSize, density: Float) {
    val w = size.width.toFloat()
    val h = size.height.toFloat()
    private val unit = min(h, w * 0.5f)
    val stickRadius = unit * 0.15f
    val leftStick = Offset(w * 0.15f, h * 0.55f)
    val rightStick = Offset(w * 0.66f, h * 0.78f)

    /** How far a tap on a stick may stray, Android's own measure for a tap. */
    val tapSlop = 8f * density
    val dpad = Offset(w * 0.34f, h * 0.78f)
    val dpadRadius = unit * 0.15f
    val face = Offset(w * 0.85f, h * 0.55f)
    val faceSpread = unit * 0.125f
    val faceRadius = unit * 0.07f
    private val margin = 16f * density
    private val shoulderW = w * 0.14f
    private val shoulderH = unit * 0.13f
    private val top = margin
    val lt = Rect(margin, top, margin + shoulderW, top + shoulderH)
    val lb = Rect(lt.right + margin * 0.5f, top, lt.right + margin * 0.5f + shoulderW, top + shoulderH)
    val rt = Rect(w - margin - shoulderW, top, w - margin, top + shoulderH)
    val rb = Rect(rt.left - margin * 0.5f - shoulderW, top, rt.left - margin * 0.5f, top + shoulderH)
    private val small = unit * 0.06f
    val back = Offset(w * 0.40f, h * 0.36f)
    val guide = Offset(w * 0.50f, h * 0.36f)
    val start = Offset(w * 0.60f, h * 0.36f)
    val smallRadius = small

    /** Face buttons, in the Xbox places: Y up, A down, X left, B right. */
    val faces = listOf(
        PadSnapshot.Y to Offset(face.x, face.y - faceSpread),
        PadSnapshot.A to Offset(face.x, face.y + faceSpread),
        PadSnapshot.X to Offset(face.x - faceSpread, face.y),
        PadSnapshot.B to Offset(face.x + faceSpread, face.y),
    )

    fun inFaces(p: Offset) = (p - face).getDistance() <= faceSpread + faceRadius * 1.6f
    fun nearestFace(p: Offset) = faces.minBy { (it.second - p).getDistance() }.first
    fun inDpad(p: Offset) = (p - dpad).getDistance() <= dpadRadius * 1.5f

    /** A plain button under `p` (shoulders, triggers, Back, Home, Start), or null. */
    fun buttonAt(p: Offset): PadButton? = when {
        lt.inflate(margin * 0.25f).contains(p) -> PadButton.LeftTrigger
        rt.inflate(margin * 0.25f).contains(p) -> PadButton.RightTrigger
        lb.inflate(margin * 0.25f).contains(p) -> PadButton.Bit(PadSnapshot.LB)
        rb.inflate(margin * 0.25f).contains(p) -> PadButton.Bit(PadSnapshot.RB)
        (p - back).getDistance() <= smallRadius * 1.5f -> PadButton.Bit(PadSnapshot.BACK)
        (p - guide).getDistance() <= smallRadius * 1.5f -> PadButton.Bit(PadSnapshot.GUIDE)
        (p - start).getDistance() <= smallRadius * 1.5f -> PadButton.Bit(PadSnapshot.START)
        else -> null
    }
}

/** A control that is either pressed or not. */
internal sealed interface PadButton {
    data class Bit(val bit: Int) : PadButton
    data object LeftTrigger : PadButton
    data object RightTrigger : PadButton
}
