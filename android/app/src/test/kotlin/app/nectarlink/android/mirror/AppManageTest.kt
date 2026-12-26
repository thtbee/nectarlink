// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.core.AppManageResult
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** What the phone answers a PC's request for one of its apps before anything runs (#762). */
class AppManageTest {
    private val none = emptySet<String>()

    @Test
    fun withTheSwitchOffOnlyAppInfoAndForceStopGo() {
        assertNull(AppManage.refusal("info", "com.example.chat", switchOn = false, protectedNow = none))
        assertNull(AppManage.refusal("force_stop", "com.example.chat", switchOn = false, protectedNow = none))
        for (action in listOf("clear_data", "off", "on", "remove", "remove_keep_data", "restore")) {
            assertEquals(action, AppManageResult.SWITCH_OFF, AppManage.refusal(action, "com.example.chat", false, none))
            assertNull(action, AppManage.refusal(action, "com.example.chat", switchOn = true, protectedNow = none))
        }
    }

    @Test
    fun protectedAppsAreRefusedEvenWithTheSwitchOn() {
        val launcher = "com.example.launcher"
        for (action in listOf("force_stop", "clear_data", "off", "on", "remove", "remove_keep_data")) {
            assertEquals(AppManageResult.PROTECTED, AppManage.refusal(action, launcher, true, setOf(launcher)))
            assertEquals(AppManageResult.PROTECTED, AppManage.refusal(action, "com.android.shell", true, none))
            assertEquals(AppManageResult.PROTECTED, AppManage.refusal(action, "app.nectarlink.android", true, none))
        }
        // Said as protected rather than "turn the switch on", which wouldn't help.
        assertEquals(AppManageResult.PROTECTED, AppManage.refusal("off", "com.android.systemui", false, none))
        // App info opens for any app.
        assertNull(AppManage.refusal("info", launcher, false, setOf(launcher)))
        assertNull(AppManage.refusal("info", "com.android.settings", false, none))
        // Restoring puts back what Android shipped, for any app, once the switch is on.
        assertNull(AppManage.refusal("restore", launcher, true, setOf(launcher)))
        assertEquals(AppManageResult.SWITCH_OFF, AppManage.refusal("restore", launcher, false, setOf(launcher)))
    }

    @Test
    fun unknownActionsAndBadNamesNeverRun() {
        assertEquals(AppManageResult.UNSUPPORTED, AppManage.refusal("clear_cache", "com.example.chat", true, none))
        assertEquals(AppManageResult.UNSUPPORTED, AppManage.refusal("", "com.example.chat", true, none))
        assertEquals(AppManageResult.FAILED, AppManage.refusal("off", "not a package", true, none))
        assertEquals(AppManageResult.FAILED, AppManage.refusal("info", "com.example.chat; reboot", true, none))
    }
}
