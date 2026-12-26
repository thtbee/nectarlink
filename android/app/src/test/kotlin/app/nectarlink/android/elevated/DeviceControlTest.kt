// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DeviceControlTest {
    @Test
    fun theKeyboardsNamedKeysMapToTheTabletsKeys() {
        assertEquals(KeyEvent.KEYCODE_ENTER, DeviceControl.keyCode("enter"))
        assertEquals(KeyEvent.KEYCODE_DEL, DeviceControl.keyCode("backspace"))
        assertEquals(KeyEvent.KEYCODE_FORWARD_DEL, DeviceControl.keyCode("delete"))
        assertEquals(KeyEvent.KEYCODE_MOVE_HOME, DeviceControl.keyCode("home"))
        assertEquals(KeyEvent.KEYCODE_PAGE_DOWN, DeviceControl.keyCode("page_down"))
        assertEquals(KeyEvent.KEYCODE_PASTE, DeviceControl.keyCode("paste"))
        // The Windows key goes to the tablet's own home screen.
        assertEquals(KeyEvent.KEYCODE_HOME, DeviceControl.keyCode("win"))
    }

    @Test
    fun functionKeysOneToTwelve() {
        assertEquals(KeyEvent.KEYCODE_F1, DeviceControl.keyCode("f1"))
        assertEquals(KeyEvent.KEYCODE_F12, DeviceControl.keyCode("f12"))
        assertNull(DeviceControl.keyCode("f13"))
        assertNull(DeviceControl.keyCode("fx"))
    }

    @Test
    fun aSuggestedWordIsTypedLetterByLetterNotPasted() {
        assertEquals(listOf("h", "e", "y", " "), DeviceControl.typedPieces("hey "))
        assertEquals(listOf("a"), DeviceControl.typedPieces("a"))
        assertEquals(listOf(""), DeviceControl.typedPieces(""))
        // Text Elevated can't type key by key is still pasted whole.
        assertEquals(listOf("héllo"), DeviceControl.typedPieces("héllo"))
        assertEquals(listOf("one\ntwo"), DeviceControl.typedPieces("one\ntwo"))
        assertEquals(listOf("👍"), DeviceControl.typedPieces("👍"))
    }

    @Test
    fun aPcSizedScreenAtDefaultSpeedMovesLikeAPc() {
        // One count is one pixel: the move goes PC_ACCELERATION times as far as its units.
        assertEquals(1.5f, DeviceControl.countsPerUnit(1f, 1920, 1080, 0), 1e-4f)
        // A smaller screen than a PC's isn't slowed down further.
        assertEquals(1.5f, DeviceControl.countsPerUnit(1f, 1280, 800, 0), 1e-4f)
    }

    @Test
    fun aBiggerScreenGetsTheSameShareOfItsWidth() {
        // A 2560 x 1600 tablet: a third more pixels than a PC's 1920, so a third more counts.
        assertEquals(2f, DeviceControl.countsPerUnit(1f, 2560, 1600, 0), 1e-4f)
        // Held the other way round, the long side still counts.
        assertEquals(2f, DeviceControl.countsPerUnit(1f, 1600, 2560, 0), 1e-4f)
    }

    @Test
    fun theTabletsOwnPointerSpeedStillCounts() {
        // Android's pointer speed (-7 to 7) scales a mouse by 2^(speed / 4), and the
        // helper's measured pixels per count already holds that: the speed must not
        // cancel out, or the tablet's setting does nothing (#651).
        val fastest = Math.pow(2.0, 7 / 4.0).toFloat()
        val counts = DeviceControl.countsPerUnit(fastest, 2560, 1600, 7)
        // Pixels moved per unit = counts x pixels per count.
        assertEquals(2f * fastest, counts * fastest, 1e-3f)
        val slowest = Math.pow(2.0, -7 / 4.0).toFloat()
        assertEquals(2f * slowest, DeviceControl.countsPerUnit(slowest, 2560, 1600, -7) * slowest, 1e-3f)
        // Out of range settings are held to Android's range.
        assertEquals(DeviceControl.countsPerUnit(1f, 1920, 1080, 7), DeviceControl.countsPerUnit(1f, 1920, 1080, 40), 1e-4f)
    }

    @Test
    fun aDeviceWhosePointerMovesFartherPerCountGetsFewerCounts() {
        // Whatever one count does on a device, the pointer ends up as far.
        val onePixel = DeviceControl.countsPerUnit(1f, 2560, 1600, 0) * 1f
        val twoPixels = DeviceControl.countsPerUnit(2f, 2560, 1600, 0) * 2f
        assertEquals(onePixel, twoPixels, 1e-4f)
        // An unknown measure moves nothing rather than dividing by zero.
        assertEquals(0f, DeviceControl.countsPerUnit(0f, 2560, 1600, 0), 0f)
    }

    @Test
    fun unknownKeysAreLeftAlone() {
        assertNull(DeviceControl.keyCode("volume_up"))
        assertNull(DeviceControl.keyCode(""))
    }
}
