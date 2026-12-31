// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

/** Virtual display flags for app windows across Android versions and display owners (#1509). */
class AppDisplayFlagsTest {
    @Test
    fun virtualDeviceDisplayUsesDeviceDisplayGroupWithoutOwnDisplayGroup() {
        val flags = AppDisplay.displayFlags(sdk = 37, public = true, virtualDevice = true)
        assertNotEquals(0, flags and AppDisplay.PUBLIC)
        assertNotEquals(0, flags and AppDisplay.SUPPORTS_TOUCH)
        assertNotEquals(0, flags and AppDisplay.TRUSTED)
        assertNotEquals(0, flags and AppDisplay.OWN_FOCUS)
        assertNotEquals(0, flags and AppDisplay.DEVICE_DISPLAY_GROUP)
        assertEquals(0, flags and AppDisplay.OWN_DISPLAY_GROUP)
    }

    @Test
    fun plainDisplayUsesOwnDisplayGroupWithoutDeviceDisplayGroup() {
        val flags = AppDisplay.displayFlags(sdk = 37, public = true, virtualDevice = false)
        assertNotEquals(0, flags and AppDisplay.PUBLIC)
        assertNotEquals(0, flags and AppDisplay.SUPPORTS_TOUCH)
        assertNotEquals(0, flags and AppDisplay.TRUSTED)
        assertNotEquals(0, flags and AppDisplay.OWN_FOCUS)
        assertNotEquals(0, flags and AppDisplay.OWN_DISPLAY_GROUP)
        assertEquals(0, flags and AppDisplay.DEVICE_DISPLAY_GROUP)
    }

    /** Only a display whose app came from the phone sends it back there when the display goes; any other ends its apps. */
    @Test
    fun onlyADisplayWithAnAppFromThePhoneKeepsItsTasks() {
        for (virtualDevice in listOf(true, false)) {
            val usual = AppDisplay.displayFlags(sdk = 35, public = true, virtualDevice = virtualDevice)
            assertNotEquals(0, usual and AppDisplay.DESTROY_CONTENT_ON_REMOVAL)
            val kept = AppDisplay.displayFlags(sdk = 35, public = true, virtualDevice = virtualDevice, keepsTasks = true)
            assertEquals(usual and AppDisplay.DESTROY_CONTENT_ON_REMOVAL.inv(), kept)
        }
    }

    @Test
    fun privateDisplayLeavesOutPublic() {
        val flags = AppDisplay.displayFlags(sdk = 34, public = false, virtualDevice = false)
        assertEquals(0, flags and AppDisplay.PUBLIC)
        assertNotEquals(0, flags and AppDisplay.OWN_CONTENT_ONLY)
        assertNotEquals(0, flags and AppDisplay.SUPPORTS_TOUCH)
    }

    @Test
    fun preAndroid13LeavesOutHiddenTiramisuAndUFlags() {
        val flags = AppDisplay.displayFlags(sdk = 31, public = true, virtualDevice = false)
        assertNotEquals(0, flags and AppDisplay.SUPPORTS_TOUCH)
        assertEquals(0, flags and AppDisplay.TRUSTED)
        assertEquals(0, flags and AppDisplay.OWN_DISPLAY_GROUP)
        assertEquals(0, flags and AppDisplay.OWN_FOCUS)
        assertEquals(0, flags and AppDisplay.DEVICE_DISPLAY_GROUP)
    }
}
