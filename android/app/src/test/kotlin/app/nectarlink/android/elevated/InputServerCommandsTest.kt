// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What the helper runs for the app: the app's own commands and nothing else. */
class InputServerCommandsTest {
    @Test
    fun theAppsOwnCommandsRun() {
        assertTrue(InputServer.isAllowedCommand("svc wifi enable"))
        assertTrue(InputServer.isAllowedCommand("hotspot on"))
        assertTrue(InputServer.isAllowedCommand("settings put system screen_brightness 128"))
        assertTrue(InputServer.isAllowedCommand("settings put system accelerometer_rotation 0"))
        assertTrue(InputServer.isAllowedCommand("settings put system user_rotation 1"))
        assertFalse(InputServer.isAllowedCommand("settings put system user_rotation 4"))
        assertFalse(InputServer.isAllowedCommand("settings put system accelerometer_rotation 1; reboot"))
        assertFalse(InputServer.isAllowedCommand("settings put system user_rotation 1 && reboot"))
        assertTrue(InputServer.isAllowedCommand(COMPILE_APP_COMMAND))
    }

    @Test
    fun locationTurnsOnAndOffAndNothingElse() {
        // Both ways for each, as the app picks one by Android version (#746).
        for (on in listOf(true, false)) {
            val commands = InputServer.locationCommands(on)
            assertEquals(2, commands.size)
            commands.forEach { assertTrue(it, InputServer.isAllowedCommand(it)) }
        }
        assertEquals("cmd location set-location-enabled true", InputServer.locationCommands(true)[0])
        assertEquals("settings put secure location_mode 0", InputServer.locationCommands(false)[1])
        // Only on and off: no other location mode, other secure settings or anything appended.
        assertFalse(InputServer.isAllowedCommand("settings put secure location_mode 1"))
        assertFalse(InputServer.isAllowedCommand("settings put secure location_providers_allowed +gps"))
        assertFalse(InputServer.isAllowedCommand("cmd location set-location-enabled true --user 10"))
        assertFalse(InputServer.isAllowedCommand("cmd location set-location-enabled true; reboot"))
    }

    @Test
    fun aPcMayUninstallOtherAppsButNeverNectarLink() {
        assertTrue(InputServer.isAllowedCommand("pm uninstall com.example.app"))
        assertTrue(InputServer.isAllowedCommand("pm uninstall org.Some_App.v2"))
        assertFalse(InputServer.isAllowedCommand("pm uninstall app.nectarlink"))
        assertFalse(InputServer.isAllowedCommand("pm uninstall app.nectarlink.dev"))
        assertFalse(InputServer.isAllowedCommand("pm uninstall sn.nectarlink.services"))
        assertFalse(InputServer.isAllowedCommand("pm uninstall com.example.app; reboot"))
        assertFalse(InputServer.isAllowedCommand("pm uninstall --user 0 com.example.app"))
        assertFalse(InputServer.isAllowedCommand("pm uninstall com"))
        assertFalse(InputServer.isAllowedCommand("pm uninstall "))
    }

    @Test
    fun markingTextsReadAllowsTheWriteOnlyForTheChange() {
        val commands = InputServer.smsReadCommands(42, "ignore").map { it.toList() }
        assertEquals(
            listOf(
                listOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow"),
                listOf(
                    "content", "update", "--uri", "content://sms/inbox",
                    "--bind", "read:i:1", "--bind", "seen:i:1",
                    "--where", "thread_id=42 AND read=0",
                ),
                listOf("appops", "set", "com.android.shell", "WRITE_SMS", "ignore"),
            ),
            commands,
        )
    }

    @Test
    fun theWriteModeIsPutBackToWhatItWas() {
        assertEquals("ignore", InputServer.parseAppOpMode("WRITE_SMS: ignore\n"))
        assertEquals("allow", InputServer.parseAppOpMode("WRITE_SMS: allow; time=+3d2h ago\n"))
        assertEquals("default", InputServer.parseAppOpMode("No operations.\n"))
        assertNull(InputServer.parseAppOpMode(""))
        assertNull(InputServer.parseAppOpMode("WRITE_SMS: reboot"))
    }

    @Test
    fun secondaryUserProfilesAndClonedAppLinesParseCleanly() {
        val dumpsys = """
            Users:
                UserInfo{0:Owner:4c13} serialNo=0
                  Type: android.os.usertype.full.SYSTEM
                  Flags: 4c13 (INITIALIZED|ADMIN|PRIMARY|FULL|SYSTEM)
                  State: RUNNING_UNLOCKED
                  Profile group: 0
                UserInfo{10:Work profile:1030} serialNo=10
                  Type: android.os.usertype.profile.MANAGED
                  Flags: 1030 (INITIALIZED|MANAGED_PROFILE|PROFILE)
                  State: RUNNING_UNLOCKED
                  Profile group: 0
                UserInfo{11:QuietWork:10b0} serialNo=11
                  Type: android.os.usertype.profile.MANAGED
                  Flags: 10b0 (INITIALIZED|MANAGED_PROFILE|QUIET_MODE|PROFILE)
                  State: RUNNING_UNLOCKED
                  Profile group: 0
                UserInfo{12:Private space:10001010} serialNo=12
                  Type: android.os.usertype.profile.PRIVATE
                  Flags: 10001010 (INITIALIZED|PROFILE|PRIVATE_PROFILE)
                  State: RUNNING_UNLOCKED
                  Profile group: 0
                UserInfo{13:Clone:20001010} serialNo=13
                  Type: android.os.usertype.profile.CLONE
                  Flags: 20001010 (INITIALIZED|PROFILE)
                  State: RUNNING_UNLOCKED
                  Profile group: 0
                UserInfo{14:LockedClone:20001010} serialNo=14
                  Type: android.os.usertype.profile.CLONE
                  Flags: 20001010 (INITIALIZED|PROFILE)
                  State: RUNNING_LOCKED
                  Profile group: 0
                UserInfo{15:Alice:412} serialNo=15
                  Type: android.os.usertype.full.SECONDARY
                  Flags: 412 (INITIALIZED|ADMIN|FULL)
                  State: RUNNING_UNLOCKED
                  Profile group: <no profile group>
                UserInfo{16:Guest:404} serialNo=16
                  Type: android.os.usertype.full.GUEST
                  Flags: 404 (GUEST|FULL)
                  State: RUNNING_UNLOCKED
                  Profile group: <no profile group>
                UserInfo{999:XSpace:2000412} running
                  profileGroupId=0
                UserInfo{100001:OutOfRange:10} serialNo=100001
                  Type: android.os.usertype.profile.CLONE
                  State: RUNNING_UNLOCKED
                  Profile group: 0
        """.trimIndent()
        assertEquals(
            listOf(
                InputServer.OwnedProfile(10, "work"),
                InputServer.OwnedProfile(13, "clone"),
                InputServer.OwnedProfile(999, "clone"),
            ),
            InputServer.parseOwnedSecondaryProfiles(dumpsys, ownerUserId = 0),
        )
        assertEquals(
            emptyList<InputServer.OwnedProfile>(),
            InputServer.parseOwnedSecondaryProfiles("UserInfo{0:Owner:4c13}\n  State: RUNNING_UNLOCKED\n  Profile group: 0"),
        )

        val activities = """
            com.whatsapp/.Main
            Activity #1: ComponentInfo{com.tencent.mm/com.tencent.mm.ui.LauncherUI}
              name=com.tencent.mm/com.tencent.mm.ui.LauncherUI
            com.whatsapp/.Main
        """.trimIndent()
        assertEquals(
            listOf("com.whatsapp", "com.tencent.mm"),
            InputServer.parseQueryActivitiesPackages(activities),
        )

        assertEquals(0, InputServer.parseAppWindowUser("0"))
        assertEquals(999, InputServer.parseAppWindowUser("999"))
        assertNull(InputServer.parseAppWindowUser("-1"))
        assertNull(InputServer.parseAppWindowUser("100001"))
        assertNull(InputServer.parseAppWindowUser("abc"))

        assertEquals(
            Elevated.SecondaryUserApp(10, "work", "com.slack", "Slack"),
            Elevated.parseSecondaryAppLine("10\twork\tcom.slack\tSlack"),
        )
        assertEquals(
            Elevated.SecondaryUserApp(999, "clone", "com.whatsapp", "WhatsApp"),
            Elevated.parseSecondaryAppLine("999\tclone\tcom.whatsapp\tWhatsApp"),
        )
        assertEquals(
            Elevated.SecondaryUserApp(128, "clone", "com.tencent.mm", ""),
            Elevated.parseSecondaryAppLine("128\tclone\tcom.tencent.mm\t"),
        )
        assertNull(Elevated.parseSecondaryAppLine("10\tprivate\tcom.slack\tSlack"))
        assertNull(Elevated.parseSecondaryAppLine("0\twork\tcom.whatsapp\tOwner"))
        assertNull(Elevated.parseSecondaryAppLine("999\tclone\tnot a package\tBad"))
    }

    @Test
    fun anythingElseIsRefused() {
        assertFalse(InputServer.isAllowedCommand("settings put system screen_brightness 256"))
        assertFalse(InputServer.isAllowedCommand("settings put global adb_enabled 1"))
        assertFalse(InputServer.isAllowedCommand("reboot"))
        assertFalse(InputServer.isAllowedCommand(""))
    }
}
