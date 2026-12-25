// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.core.Core.RemoteAccess
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LaserAimTest {
    private val aim = LaserAim()

    @Test
    fun `a still phone keeps the dot under the finger`() {
        aim.press(0.2f, 0.3f)
        repeat(5) { assertFalse(aim.tilt(yaw = 1.4f, pitch = -0.2f)) }
        assertEquals(0.2f, aim.x)
        assertEquals(0.3f, aim.y)
    }

    @Test
    fun `tilting moves it from there, also across north`() {
        aim.press(0.2f, 0.3f)
        aim.tilt(yaw = 3.1f, pitch = 0f)
        assertTrue(aim.tilt(yaw = 3.1f + 0.13f - 2 * Math.PI.toFloat(), pitch = 0.1f))
        assertEquals(0.4f, aim.x, 0.001f)
        assertEquals(0.5f, aim.y, 0.001f)
    }

    @Test
    fun `a finger that drags it leads until it lifts`() {
        aim.press(0.2f, 0.3f)
        aim.tilt(yaw = 0f, pitch = 0f)
        aim.drag(0.6f, 0.7f)
        assertFalse(aim.tilt(yaw = 0.3f, pitch = 0.3f))
        assertEquals(0.6f, aim.x)
        assertEquals(0.7f, aim.y)
        aim.press(0.5f, 0.5f)
        aim.tilt(yaw = 0.3f, pitch = 0.3f)
        assertTrue(aim.tilt(yaw = 0.2f, pitch = 0.3f))
    }

    @Test
    fun `the volume keys turn slides only on the presentation page`() {
        for (mode in RemoteMode.entries) {
            assertEquals(mode == RemoteMode.Presentation, volumeKeysTurnSlides(mode, pageActive = true, online = true, RemoteAccess.Allowed))
        }
        assertFalse(volumeKeysTurnSlides(RemoteMode.Presentation, pageActive = false, online = true, RemoteAccess.Allowed))
        assertFalse(volumeKeysTurnSlides(RemoteMode.Presentation, pageActive = true, online = false, RemoteAccess.Allowed))
        assertFalse(volumeKeysTurnSlides(RemoteMode.Presentation, pageActive = true, online = true, RemoteAccess.Denied))
    }
}
