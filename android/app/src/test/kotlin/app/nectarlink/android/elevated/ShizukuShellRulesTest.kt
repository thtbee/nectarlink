// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.BuildConfig
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShizukuShellRulesTest {
    private val own = BuildConfig.APPLICATION_ID

    @Test
    fun takesOnlyTheTokensElevatedMakes() {
        assertTrue(ShizukuShellRules.isToken("0123456789abcdef".repeat(3)))
        assertFalse(ShizukuShellRules.isToken("0123456789ABCDEF".repeat(3)))
        assertFalse(ShizukuShellRules.isToken("abc"))
        assertFalse(ShizukuShellRules.isToken("0123456789abcdef".repeat(3) + " ; reboot"))
    }

    @Test
    fun runsTheGrantsElevatedAsksForItsOwnPackage() {
        listOf(
            "pm grant $own android.permission.WRITE_SECURE_SETTINGS",
            "pm grant --user 10 $own android.permission.WRITE_SECURE_SETTINGS",
            "appops set $own GET_USAGE_STATS allow",
            "appops set $own WRITE_SETTINGS allow",
            "cmd notification allow_dnd $own",
            "cmd notification allow_listener $own/app.nectarlink.android.notifications.NotificationListener",
        ).forEach { assertTrue(it, ShizukuShellRules.isGrant(it)) }
    }

    @Test
    fun refusesAnythingElse() {
        listOf(
            "pm grant com.example.other android.permission.WRITE_SECURE_SETTINGS",
            "pm grant --user 10 com.example.other android.permission.WRITE_SECURE_SETTINGS",
            "pm grant --user all $own android.permission.WRITE_SECURE_SETTINGS",
            "pm grant $own android.permission.WRITE_SECURE_SETTINGS; reboot",
            "appops set $own GET_USAGE_STATS deny",
            "appops set com.example.other GET_USAGE_STATS allow",
            "cmd notification allow_listener com.example.other/$own.Listener",
            "cmd notification allow_dnd com.example.other",
            "pm uninstall $own",
            "reboot",
            "",
        ).forEach { assertFalse(it, ShizukuShellRules.isGrant(it)) }
    }

    @Test
    fun readsThePortTheHelperListensOn() {
        assertEquals(43567, ShizukuShellRules.readyPort("ready 43567"))
        assertNull(ShizukuShellRules.readyPort("can't inject input: java.lang.SecurityException"))
        assertNull(ShizukuShellRules.readyPort("ready 0"))
        assertNull(ShizukuShellRules.readyPort("ready 70000"))
        assertNull(ShizukuShellRules.readyPort(""))
    }

    @Test
    fun theServiceVersionChangesWithEveryInstall() {
        val apk = "/data/app/~~a1==/app.nectarlink.android-b2==/base.apk"
        val same = ShizukuShellRules.serviceVersion(17, apk)
        assertEquals(same, ShizukuShellRules.serviceVersion(17, apk))
        // An update, and a reinstall of the same version, which lands somewhere new.
        assertNotEquals(same, ShizukuShellRules.serviceVersion(18, apk))
        assertNotEquals(same, ShizukuShellRules.serviceVersion(17, "/data/app/~~c3==/app.nectarlink.android-d4==/base.apk"))
        listOf(0, 1, Int.MAX_VALUE).forEach { code ->
            assertTrue(ShizukuShellRules.serviceVersion(code, apk) >= 0)
            assertTrue(ShizukuShellRules.serviceVersion(code, "") >= 0)
        }
    }

    @Test
    fun aKeptHelperIsSavedAndReadBack() {
        val token = "0123456789abcdef".repeat(3)
        val kept = ShizukuShellRules.KeptHelper(123456, 40123, token)
        assertEquals(kept, ShizukuShellRules.KeptHelper.decode(kept.encode()))
        assertTrue(kept.isFrom(123456))
        // A helper from the install before is stopped, not reconnected to.
        assertFalse(kept.isFrom(654321))
    }

    @Test
    fun aDamagedKeptHelperIsNone() {
        val token = "0123456789abcdef".repeat(3)
        listOf(
            null,
            "",
            "123456 40123",
            "123456 40123 $token extra",
            "x 40123 $token",
            "-1 40123 $token",
            "123456 0 $token",
            "123456 70000 $token",
            "123456 40123 ${token.uppercase()}",
            "123456 40123 abc",
        ).forEach { assertNull(it, ShizukuShellRules.KeptHelper.decode(it)) }
    }

    @Test
    fun boundedReaderRejectsOversizedInput() {
        val okReader = java.io.StringReader("hello\r\nworld\n")
        with(InputServer) {
            assertEquals("hello", okReader.nextLine(16))
            assertEquals("world", okReader.nextLine(16))
            assertNull(okReader.nextLine(16))
        }

        val oversized = java.io.StringReader("a".repeat(200))
        val threw = runCatching {
            with(InputServer) { oversized.nextLine(128) }
        }.isFailure
        assertTrue("expected IOException on line exceeding maxChars", threw)

        assertTrue(app.nectarlink.android.service.PcAutoStart.OPEN_COMMAND.contains("$own/"))
    }
}
