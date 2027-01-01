// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What `am start` said, as the PC hears it when an app window's app never starts (#760). */
class AppDisplayLaunchTest {
    @Test
    fun samePackageUsesTheSelectedProfilesLauncher() {
        val pkg = "com.example"
        val personal = AppDisplay.launchCommand(pkg, 7, 0) { name, user ->
            assertEquals(0, user)
            "$name/.Personal"
        }.toList()
        val work = AppDisplay.launchCommand(pkg, 7, 10) { name, user ->
            assertEquals(10, user)
            "$name/.Work"
        }.toList()

        assertFalse("--user" in personal)
        assertTrue("$pkg/.Personal" in personal)
        assertTrue(listOf("--user", "10") in work.windowed(2))
        assertTrue("$pkg/.Work" in work)
    }

    @Test
    fun theAppItselfIsStartedWithoutAnythingAboutItsCard() {
        // EXCLUDE_FROM_RECENTS would stay with a task that's moved to the phone's screen, which Android then closes.
        for ((user, cloned) in listOf(0 to false, 10 to false, 999 to true)) {
            val command = AppDisplay.launchCommand("com.example", 7, user, cloned) { name, _ -> "$name/.Main" }.toList()
            assertEquals("NEW_TASK and MULTIPLE_TASK only", 0x18000000, command[command.indexOf("-f") + 1].toInt())
        }
    }

    /** As a home screen does it: the app's icon on the phone then goes on where the window was. */
    @Test
    fun theAppStartsAsFromItsIcon() {
        for (activity in listOf<String?>("com.example/.Main", null)) {
            val command = AppDisplay.launchCommand("com.example", 7, 0) { _, _ -> activity }.toList()
            assertTrue(listOf("-a", "android.intent.action.MAIN") in command.windowed(2))
            assertTrue(listOf("-c", "android.intent.category.LAUNCHER") in command.windowed(2))
            // Android compares the package too, and a home screen names only the activity.
            assertEquals(activity == null, "-p" in command)
            assertEquals(activity != null, "-n" in command)
        }
    }

    @Test
    fun unresolvedWorkActivityKeepsTheWorkUser() {
        val pkg = "com.example"
        val command = AppDisplay.launchCommand(pkg, 7, 10) { _, user ->
            assertEquals(10, user)
            null
        }.toList()

        assertTrue(listOf("--user", "10") in command.windowed(2))
        assertTrue(listOf("-p", pkg) in command.windowed(2))
        assertFalse("-n" in command)
    }

    @Test
    fun aClonedAppFallsBackToTheOwnersLauncherInItsOwnUser() {
        val pkg = "com.example"
        val asked = ArrayList<Int>()
        val command = AppDisplay.launchCommand(pkg, 7, 999, cloned = true) { name, user ->
            asked += user
            if (user == 0) "$name/.Main" else null
        }.toList()

        assertEquals(listOf(999, 0), asked)
        assertTrue(listOf("--user", "999") in command.windowed(2))
        assertTrue(listOf("-n", "$pkg/.Main") in command.windowed(2))
    }

    @Test
    fun aMissingActivityIsTheReason() {
        val said = """
            Starting: Intent { flg=0x18000000 cmp=com.example/.Main }
            Error type 3
            Error: Activity class {com.example/com.example.Main} does not exist.
        """.trimIndent()
        assertEquals(
            "Error type 3 Error: Activity class {com.example/com.example.Main} does not exist.",
            AppDisplay.launchFailure(said),
        )
    }

    @Test
    fun aRefusalIsTheReason() {
        val said = "Starting: Intent { cmp=com.example/.Main }\n" +
            "java.lang.SecurityException: Permission Denial: starting Intent not exported from uid 10123\n"
        assertEquals(
            "java.lang.SecurityException: Permission Denial: starting Intent not exported from uid 10123",
            AppDisplay.launchFailure(said),
        )
    }

    @Test
    fun aStartIsNoFailure() {
        assertNull(AppDisplay.launchFailure("Starting: Intent { cmp=com.example/.Main }\n"))
        assertNull(
            AppDisplay.launchFailure(
                "Starting: Intent { cmp=com.example/.Main }\n" +
                    "Warning: Activity not started, its current task has been brought to the front\n",
            ),
        )
        assertNull(AppDisplay.launchFailure(""))
    }

    @Test
    fun aLongReasonIsCutShort() {
        val reason = AppDisplay.launchFailure("Error: " + "x".repeat(1_000))
        assertTrue(reason!!.length <= 200)
    }
}
