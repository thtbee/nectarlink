// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What `am start` said, as the PC hears it when an app window's app never starts (#760). */
class AppDisplayLaunchTest {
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
