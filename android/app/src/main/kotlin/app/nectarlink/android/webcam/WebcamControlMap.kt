// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.webcam

import android.hardware.camera2.CameraMetadata
import kotlin.math.roundToInt

/**
 * The whole numbers of the webcam's camera controls (`docs/protocol/webcam.md`
 * §5) and what CameraX and Camera2 take for them. Apart from the camera,
 * so each can be checked without one.
 */
internal object WebcamControlMap {
    const val FOCUS_CONTINUOUS = "continuous"
    const val FOCUS_POINT = "point"
    const val FOCUS_LOCKED = "locked"
    const val FOCUS_MANUAL = "manual"

    const val WB_AUTO = "auto"
    const val WB_LOCKED = "locked"

    /** A point or a distance is in thousandths. */
    const val THOUSAND = 1000

    /** The white balance presets a camera may have, by the name on the wire. */
    val whiteBalancePresets: Map<String, Int> = linkedMapOf(
        "incandescent" to CameraMetadata.CONTROL_AWB_MODE_INCANDESCENT,
        "fluorescent" to CameraMetadata.CONTROL_AWB_MODE_FLUORESCENT,
        "daylight" to CameraMetadata.CONTROL_AWB_MODE_DAYLIGHT,
        "cloudy" to CameraMetadata.CONTROL_AWB_MODE_CLOUDY_DAYLIGHT,
    )

    /**
     * What one step of exposure compensation is, in hundredths of a stop,
     * from the [numerator] and [denominator] of the stops it is (1/3 is 33);
     * 0 when the camera has no step.
     */
    fun stepHundredths(numerator: Int, denominator: Int): Int {
        if (denominator <= 0 || numerator <= 0) return 0
        return (numerator * 100f / denominator).roundToInt().coerceAtLeast(1)
    }

    /** The index of the step nearest [hundredths] of a stop, within [lower] and [upper]. */
    fun exposureIndex(hundredths: Int, stepHundredths: Int, lower: Int, upper: Int): Int {
        if (stepHundredths <= 0) return 0
        return (hundredths.toFloat() / stepHundredths).roundToInt().coerceIn(lower, upper)
    }

    /**
     * The lens's focus in diopters for a [distance] from 0 (the nearest it
     * focuses, [nearestDiopters]) to 1000 (infinity, 0 diopters).
     */
    fun diopters(distance: Int, nearestDiopters: Float): Float =
        nearestDiopters * (1f - distance.coerceIn(0, THOUSAND) / THOUSAND.toFloat())

    /** The inverse of [diopters]. */
    fun distanceOf(diopters: Float, nearestDiopters: Float): Int {
        if (nearestDiopters <= 0f) return THOUSAND
        return ((1f - diopters / nearestDiopters) * THOUSAND).roundToInt().coerceIn(0, THOUSAND)
    }

    /** The preset names a camera takes, from the AWB modes it lists, in the order the wire has them. */
    fun whiteBalanceModes(awbModes: IntArray, lockAvailable: Boolean): List<String> {
        if (CameraMetadata.CONTROL_AWB_MODE_AUTO !in awbModes) return emptyList()
        return buildList {
            add(WB_AUTO)
            if (lockAvailable) add(WB_LOCKED)
            whiteBalancePresets.forEach { (name, mode) -> if (mode in awbModes) add(name) }
        }
    }
}
