// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.BuildConfig
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GiveBackTest {
    private val pkg = BuildConfig.APPLICATION_ID
    private val all = GiveBack.Shared.entries.map { it.key }.toSet()

    @Test
    fun turningElevatedOffGivesBackEverythingItsHelperGrants() {
        val commands = GiveBack.commands(pkg, sdk = 35, given = all)
        assertEquals(
            listOf(
                "appops set $pkg MANAGE_ONGOING_CALLS default",
                "appops set $pkg android:receive_sensitive_notifications default",
                "appops set $pkg READ_CLIPBOARD_IN_BACKGROUND default",
                "appops set $pkg PROJECT_MEDIA default",
                "appops set $pkg WRITE_SETTINGS default",
                "appops set $pkg GET_USAGE_STATS default",
                "cmd notification disallow_dnd $pkg",
                "pm revoke $pkg android.permission.WRITE_SECURE_SETTINGS",
            ),
            commands,
        )
        // WRITE_SECURE_SETTINGS goes last, after everything else the helper set.
        assertEquals(HelperAllowedCommands.SECURE_SETTINGS_REVOKE, commands.last())
        // The sensitive-notification access by the name the Play build already resets it with.
        assertTrue(InputServer.SENSITIVE_RESET.joinToString(" ") in commands)
        assertTrue(InputServer.PROJECT_MEDIA_RESET.joinToString(" ") in commands)
    }

    @Test
    fun everyAppOpTheHelperAllowsAsItStartsIsSetBack() {
        val given = GiveBack.commands(pkg, sdk = 35, given = all)
        for (play in listOf(false, true)) {
            for (grant in InputServer.startGrants(play, sdk = 35).map { it.toList() }) {
                val back = when {
                    grant[0] == "appops" -> "appops set $pkg ${grant[3]} default".takeIf { grant[4] == "allow" }
                    grant.take(3) == listOf("cmd", "notification", "allow_dnd") -> "cmd notification disallow_dnd $pkg"
                    grant.take(2) == listOf("pm", "grant") -> "pm revoke $pkg ${grant[3]}"
                    else -> null
                } ?: continue
                // RECEIVE_SENSITIVE_NOTIFICATIONS is set back by its lowercase name.
                val expected = back.replace("RECEIVE_SENSITIVE_NOTIFICATIONS", "android:receive_sensitive_notifications")
                assertTrue("play=$play: $expected", expected in given)
            }
        }
    }

    @Test
    fun whatTheUserGaveThemselvesStays() {
        val commands = GiveBack.commands(pkg, sdk = 35, given = emptySet())
        assertFalse(commands.any { "WRITE_SETTINGS" in it && "SECURE" !in it })
        assertFalse(commands.any { "GET_USAGE_STATS" in it })
        assertFalse(commands.any { "dnd" in it })
        assertEquals(
            listOf("cmd notification disallow_dnd $pkg"),
            GiveBack.commands(pkg, sdk = 35, given = setOf("dnd")) - commands.toSet(),
        )
        // What isn't in Android's settings goes either way.
        for (op in listOf("MANAGE_ONGOING_CALLS", "READ_CLIPBOARD_IN_BACKGROUND", "PROJECT_MEDIA")) {
            assertTrue(op, "appops set $pkg $op default" in commands)
        }
        assertTrue(HelperAllowedCommands.SECURE_SETTINGS_REVOKE in commands)
    }

    @Test
    fun usbDebuggingGoesOffApartFromTheRest() {
        // #1791: Android may end the helper with it, so it's never among the others.
        assertFalse(GiveBack.USB_DEBUGGING_OFF in GiveBack.commands(pkg, sdk = 35, given = all))
        assertTrue(HelperAllowedCommands.isGiveBackCommand(GiveBack.USB_DEBUGGING_OFF))
        assertFalse(HelperAllowedCommands.isGiveBackCommand("settings put global adb_enabled 1"))
    }

    @Test
    fun olderAndroidGetsOnlyWhatItHas() {
        val android11 = GiveBack.commands(pkg, sdk = 30, given = all)
        assertFalse(android11.any { "MANAGE_ONGOING_CALLS" in it })
        assertFalse(android11.any { "receive_sensitive_notifications" in it })
        val android14 = GiveBack.commands(pkg, sdk = 34, given = all)
        assertTrue("appops set $pkg MANAGE_ONGOING_CALLS default" in android14)
        assertFalse(android14.any { "receive_sensitive_notifications" in it })
    }

    @Test
    fun theHelperRunsOnlyWhatTurningElevatedOffGivesBack() {
        for (cmd in GiveBack.commands(pkg, sdk = 35, given = all)) assertTrue(cmd, HelperAllowedCommands.isGiveBackCommand(cmd))
        for (cmd in listOf(
            "appops set $pkg PROJECT_MEDIA allow",
            "pm grant $pkg android.permission.WRITE_SECURE_SETTINGS",
            "appops set com.example.app PROJECT_MEDIA default",
            "pm revoke com.example.app android.permission.WRITE_SECURE_SETTINGS",
            "cmd notification allow_dnd $pkg",
            "svc wifi enable",
            "",
        )) {
            assertFalse(cmd, HelperAllowedCommands.isGiveBackCommand(cmd))
        }
        // `CW` lines carry their number like the other writes the app waits on.
        assertEquals(Pair(3L, "pm revoke $pkg android.permission.WRITE_SECURE_SETTINGS"), HelperAllowedCommands.parseAckedCommand("3 pm revoke $pkg android.permission.WRITE_SECURE_SETTINGS"))
        for (bad in listOf("", "3", "3 ", "x svc wifi enable", "-3 svc wifi enable")) {
            assertNull(bad, HelperAllowedCommands.parseAckedCommand(bad))
        }
    }
}
