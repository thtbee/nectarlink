// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

/**
 * Where the laser's dot is while it's held, in fractions of the PC's screen. It starts under
 * the finger and follows the phone's tilt from there; once the finger drags it, the finger
 * leads and the tilt is left out, so the two never pull it apart.
 */
internal class LaserAim {
    var x = 0.5f
        private set
    var y = 0.5f
        private set
    private var fingerLeads = false

    /** The tilt that stands for where the finger landed; null until the sensor's first word. */
    private var zero: Pair<Float, Float>? = null
    private var landedX = x
    private var landedY = y

    fun press(atX: Float, atY: Float) {
        x = atX.coerceIn(0f, 1f)
        y = atY.coerceIn(0f, 1f)
        landedX = x
        landedY = y
        fingerLeads = false
        zero = null
    }

    fun drag(toX: Float, toY: Float) {
        fingerLeads = true
        x = toX.coerceIn(0f, 1f)
        y = toY.coerceIn(0f, 1f)
    }

    /** The phone's [yaw] and [pitch] in radians; true when the dot moved. */
    fun tilt(yaw: Float, pitch: Float): Boolean {
        if (fingerLeads) return false
        val (zeroYaw, zeroPitch) = zero ?: run {
            zero = yaw to pitch
            return false
        }
        var turned = yaw - zeroYaw
        if (turned > PI) turned -= 2 * PI
        if (turned < -PI) turned += 2 * PI
        val nextX = (landedX + turned / YAW_FOR_WIDTH).coerceIn(0f, 1f)
        val nextY = (landedY + (pitch - zeroPitch) / PITCH_FOR_HEIGHT).coerceIn(0f, 1f)
        if (nextX == x && nextY == y) return false
        x = nextX
        y = nextY
        return true
    }

    private companion object {
        const val PI = Math.PI.toFloat()

        /** About 35 degrees sweeps the whole screen. */
        const val YAW_FOR_WIDTH = 0.65f
        const val PITCH_FOR_HEIGHT = 0.50f
    }
}
