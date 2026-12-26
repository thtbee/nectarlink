// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SystemServiceBridgeTest {
    @Test
    fun parsesAllSupportedElevatedCommands() {
        val own = "app.nectarlink"
        assertEquals(
            SystemServiceCommand.ExpandNotifications,
            SystemServiceBridge.parseCommand("cmd statusbar expand-notifications", own),
        )
        assertEquals(SystemServiceCommand.SetWifi(true), SystemServiceBridge.parseCommand("svc wifi enable", own))
        assertEquals(SystemServiceCommand.SetWifi(false), SystemServiceBridge.parseCommand("svc wifi disable", own))
        assertEquals(SystemServiceCommand.SetBluetooth(true), SystemServiceBridge.parseCommand("svc bluetooth enable", own))
        assertEquals(SystemServiceCommand.SetBluetooth(false), SystemServiceBridge.parseCommand("svc bluetooth disable", own))
        assertEquals(SystemServiceCommand.SetHotspot(true), SystemServiceBridge.parseCommand("hotspot on", own))
        assertEquals(SystemServiceCommand.SetHotspot(false), SystemServiceBridge.parseCommand("hotspot off", own))
        assertEquals(SystemServiceCommand.SetHotspot(true), SystemServiceBridge.parseCommand("cmd wifi start-softap", own))
        assertEquals(SystemServiceCommand.SetHotspot(false), SystemServiceBridge.parseCommand("cmd wifi stop-softap", own))
        assertEquals(
            SystemServiceCommand.ProvisionPermissions,
            SystemServiceBridge.parseCommand("appops set app.nectarlink GET_USAGE_STATS allow", own),
        )
        assertEquals(
            SystemServiceCommand.LaunchPcStartActivity,
            SystemServiceBridge.parseCommand("am start -n app.nectarlink/app.nectarlink.android.service.PcStartActivity", own),
        )
        assertEquals(
            SystemServiceCommand.SetBrightness(128),
            SystemServiceBridge.parseCommand("settings put system screen_brightness 128", own),
        )
        assertEquals(
            SystemServiceCommand.UninstallPackage("com.example.app"),
            SystemServiceBridge.parseCommand("pm uninstall com.example.app", own),
        )
    }

    @Test
    fun rejectsDisallowedCommandsAndOwnPackageUninstall() {
        val own = "app.nectarlink"
        assertNull(SystemServiceBridge.parseCommand("pm uninstall app.nectarlink", own))
        assertNull(SystemServiceBridge.parseCommand("pm uninstall app.nectarlink.dev", own))
        assertNull(SystemServiceBridge.parseCommand("pm uninstall app.nectarlink.services", own))
        assertNull(SystemServiceBridge.parseCommand("pm uninstall sn.nectarlink.services", own))
        assertNull(SystemServiceBridge.parseCommand("am start -n app.nectarlink/app.nectarlink.android.MainActivity", own))
        assertNull(SystemServiceBridge.parseCommand("pm uninstall com.example; rm -rf /", own))
        assertNull(SystemServiceBridge.parseCommand("settings put system screen_brightness 300", own))
        assertNull(SystemServiceBridge.parseCommand("settings put system screen_brightness -1", own))
        assertNull(SystemServiceBridge.parseCommand("rm -rf /", own))
    }
}
