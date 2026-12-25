// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class LeftoverHelpersTest {
    @get:Rule
    val proc = TemporaryFolder()

    private val token = "0f".repeat(24)
    private val old = "/data/app/~~aa==/app.nectarlink-bb==/base.apk"
    private val helper = listOf("app_process", "/system/bin", InputServer::class.java.name, token)

    private fun leftover(
        pid: Int = 7,
        args: List<String> = helper,
        apk: String? = old,
        gone: Boolean = true,
    ) = LeftoverHelpers.isLeftover(LeftoverHelpers.Process(pid, args, apk), ownPid = 1) { gone }

    @Test
    fun `a helper whose apk is gone is a leftover`() {
        assertTrue(leftover())
        assertTrue(leftover(args = listOf("/system/bin/app_process64") + helper.drop(1)))
    }

    @Test
    fun `anything still of use to someone is left alone`() {
        assertFalse("this helper", leftover(pid = 1))
        // Another user's NectarLink, a clone or a .dev build in use: its APK is there.
        assertFalse(leftover(gone = false))
        assertFalse("ends by itself", leftover(args = helper + InputServer.STAY))
        assertFalse("its shell", leftover(args = listOf("sh", "-c", "CLASSPATH=$old ${helper.joinToString(" ")}")))
        assertFalse(leftover(args = helper.dropLast(1) + "not-a-token"))
        assertFalse(leftover(args = helper.toMutableList().also { it[2] = "com.example.Server" }))
        assertFalse("not known", leftover(apk = null))
        assertFalse("a card that's out", leftover(apk = "/mnt/expand/u/app/app.nectarlink-bb==/base.apk"))
    }

    @Test
    fun `processes are read as proc shows them`() {
        fun process(pid: String, args: List<String>, env: List<String>): File = proc.newFolder(pid).also { dir ->
            File(dir, "cmdline").writeText(args.joinToString("") { "$it\u0000" })
            File(dir, "environ").writeText(env.joinToString("") { "$it\u0000" })
        }
        assertEquals(
            LeftoverHelpers.Process(42, helper, old),
            LeftoverHelpers.read(process("42", helper, listOf("PATH=/system/bin", "CLASSPATH=$old"))),
        )
        assertNull(LeftoverHelpers.read(process("43", listOf("logcat"), listOf("CLASSPATH=$old"))))
        assertNull("it ended meanwhile", LeftoverHelpers.read(File(proc.root, "44")))
        assertNull(LeftoverHelpers.read(File(proc.root, "self")))
    }
}
