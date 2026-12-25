// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.services.client

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What a PC may have the helper do to the phone's apps (#762), and what it may never touch. */
class AppManageContractTest {
    private val c = NectarlinkServiceContract

    @Test
    fun authenticatorsStayOnThePhone() {
        for (pkg in c.AUTHENTICATOR_PACKAGES) {
            assertTrue(c.isProtectedApp(pkg))
            assertFalse(c.isAllowedUninstallPackage(pkg))
            for (action in c.APP_ACTIONS) assertNull(action, c.appManageCommand(action, pkg))
        }
    }

    @Test
    fun eachActionIsOneFixedCommandForTheMainUser() {
        val pkg = "com.example.chat"
        assertEquals(
            listOf("am", "start", "--user", "0", "-a", "android.settings.APPLICATION_DETAILS_SETTINGS", "-d", "package:$pkg"),
            c.appManageCommand(c.APP_INFO, pkg),
        )
        assertEquals(listOf("am", "force-stop", "--user", "0", pkg), c.appManageCommand(c.APP_FORCE_STOP, pkg))
        assertEquals(listOf("pm", "clear", "--user", "0", pkg), c.appManageCommand(c.APP_CLEAR_DATA, pkg))
        assertEquals(listOf("pm", "disable-user", "--user", "0", pkg), c.appManageCommand(c.APP_OFF, pkg))
        assertEquals(listOf("pm", "enable", "--user", "0", pkg), c.appManageCommand(c.APP_ON, pkg))
        assertEquals(listOf("pm", "uninstall", "--user", "0", pkg), c.appManageCommand(c.APP_REMOVE, pkg))
        assertEquals(listOf("pm", "uninstall", "-k", "--user", "0", pkg), c.appManageCommand(c.APP_REMOVE_KEEP_DATA, pkg))
        assertEquals(
            listOf("cmd", "package", "install-existing", "--user", "0", pkg),
            c.appManageCommand(c.APP_RESTORE, pkg),
        )
        assertEquals(
            c.APP_ACTIONS,
            setOf("info", "force_stop", "clear_data", "off", "on", "remove", "remove_keep_data", "restore"),
        )
        for (action in c.APP_ACTIONS) {
            // The package is always one argument of its own, last or in package:.
            val command = c.appManageCommand(action, pkg)!!
            assertTrue(command.last() == pkg || command.last() == "package:$pkg")
        }
    }

    @Test
    fun nothingButAPackageNameAndAKnownActionGetsACommand() {
        for (bad in listOf("", "chat", "com..chat", "com.example.chat; reboot", "com.example.chat --user 10", "-k", "com.example/.Main")) {
            for (action in c.APP_ACTIONS) assertNull("$action $bad", c.appManageCommand(action, bad))
        }
        for (action in listOf("clear_cache", "uninstall", "keep", "", "OFF", "off ", "remove ")) {
            assertNull(action, c.appManageCommand(action, "com.example.chat"))
        }
    }

    @Test
    fun theAppsAndroidAndNectarLinkNeedAreNeverStoppedClearedOrTurnedOff() {
        val mustStay = listOf(
            "com.android.systemui",
            "com.android.settings",
            // Elevated runs as the shell: turning it off would end Elevated.
            "com.android.shell",
            "com.android.phone",
            "com.android.permissioncontroller",
            "com.google.android.permissioncontroller",
            "com.android.webview",
            "com.google.android.webview",
            "com.android.packageinstaller",
            "com.google.android.packageinstaller",
            "app.nectarlink.android",
            "app.nectarlink.android.dev",
            c.SERVICE_PACKAGE,
        )
        for (pkg in mustStay) {
            assertTrue(pkg, c.isProtectedApp(pkg))
            for (action in c.APP_ACTIONS - c.APP_INFO - c.APP_RESTORE) {
                assertNull("$action $pkg", c.appManageCommand(action, pkg))
            }
            // App info opens for any app: it changes nothing. Restoring only puts back what Android shipped.
            assertEquals("package:$pkg", c.appManageCommand(c.APP_INFO, pkg)!!.last())
            assertEquals(pkg, c.appManageCommand(c.APP_RESTORE, pkg)!!.last())
        }
        // The phone's home screen, keyboard and the like, as it reads them when asked.
        val launcher = "com.example.launcher"
        assertFalse(c.isProtectedApp(launcher))
        assertTrue(c.isProtectedApp(launcher, setOf(launcher)))
        assertNull(c.appManageCommand(c.APP_OFF, launcher, setOf(launcher)))
        // Play services and other preinstalled apps stay allowed: they're what people turn off.
        assertFalse(c.isProtectedApp("com.google.android.gms"))
        assertFalse(c.isProtectedApp("com.android.chrome"))
        assertFalse(c.isProtectedApp("com.facebook.appmanager"))
    }

    @Test
    fun onlyAppInfoAndForceStopGoWithoutTheSwitch() {
        assertFalse(c.appActionNeedsSwitch(c.APP_INFO))
        assertFalse(c.appActionNeedsSwitch(c.APP_FORCE_STOP))
        assertTrue(c.appActionNeedsSwitch(c.APP_CLEAR_DATA))
        assertTrue(c.appActionNeedsSwitch(c.APP_OFF))
        assertTrue(c.appActionNeedsSwitch(c.APP_ON))
        assertTrue(c.appActionNeedsSwitch(c.APP_REMOVE))
        assertTrue(c.appActionNeedsSwitch(c.APP_REMOVE_KEEP_DATA))
        assertTrue(c.appActionNeedsSwitch(c.APP_RESTORE))
    }

    @Test
    fun aCommandWorkedOnlyWhenItSaysSo() {
        assertTrue(c.appManageSucceeded(c.APP_CLEAR_DATA, 0, "Success\n"))
        assertFalse(c.appManageSucceeded(c.APP_CLEAR_DATA, 0, "Failed\n"))
        assertFalse(c.appManageSucceeded(c.APP_CLEAR_DATA, 0, ""))
        assertFalse(c.appManageSucceeded(c.APP_CLEAR_DATA, 1, "Success\n"))
        assertTrue(c.appManageSucceeded(c.APP_OFF, 0, "Package com.example.chat new state: disabled-user\n"))
        assertFalse(c.appManageSucceeded(c.APP_OFF, 0, "Package com.example.chat new state: enabled\n"))
        assertTrue(c.appManageSucceeded(c.APP_ON, 0, "Package com.example.chat new state: enabled\n"))
        assertFalse(c.appManageSucceeded(c.APP_ON, 0, "Package com.example.chat new state: disabled-user\n"))
        // An app whose name says "Exception" is still fine.
        assertTrue(c.appManageSucceeded(c.APP_OFF, 0, "Package com.example.Exception new state: disabled-user\n"))
        assertFalse(
            c.appManageSucceeded(
                c.APP_OFF,
                255,
                "Exception occurred while executing 'disable-user':\njava.lang.SecurityException: Shell cannot change component state\n",
            ),
        )
        assertFalse(c.appManageSucceeded(c.APP_OFF, 0, "Exception occurred while executing 'disable-user':\n"))
        assertTrue(c.appManageSucceeded(c.APP_FORCE_STOP, 0, ""))
        assertFalse(c.appManageSucceeded(c.APP_FORCE_STOP, 0, "Security exception: Permission Denial\n"))
        assertTrue(c.appManageSucceeded(c.APP_INFO, 0, "Starting: Intent { act=android.settings.APPLICATION_DETAILS_SETTINGS dat=package:com.example.chat }\n"))
        assertFalse(
            c.appManageSucceeded(
                c.APP_INFO,
                0,
                "Starting: Intent { act=android.settings.APPLICATION_DETAILS_SETTINGS }\nError: Activity not started, unable to resolve Intent\n",
            ),
        )
        assertFalse(c.appManageSucceeded("clear_cache", 0, "Success\n"))
        for (action in listOf(c.APP_REMOVE, c.APP_REMOVE_KEEP_DATA)) {
            assertTrue(action, c.appManageSucceeded(action, 0, "Success\n"))
            assertFalse(action, c.appManageSucceeded(action, 0, "Failure [DELETE_FAILED_INTERNAL_ERROR]\n"))
            assertFalse(action, c.appManageSucceeded(action, 1, "Success\n"))
        }
        assertTrue(c.appManageSucceeded(c.APP_RESTORE, 0, "Package com.example.bloat installed for user: 0\n"))
        assertFalse(c.appManageSucceeded(c.APP_RESTORE, 0, "Package com.example.bloat doesn\'t exist\n"))
        assertFalse(c.appManageSucceeded(c.APP_RESTORE, 1, "Failure [NameNotFoundException]\n"))
    }

    @Test
    fun managingAppsNeverGoesThroughTheGeneralCommandLine() {
        // A PC's requests run on their own connection (`MANAGE`), never as `C` commands.
        for (action in c.APP_ACTIONS) {
            val line = c.appManageCommand(action, "com.example.chat")!!.joinToString(" ")
            assertFalse(line, c.isAllowedShellCommand(line, setOf("app.nectarlink.android")))
        }
    }
}
