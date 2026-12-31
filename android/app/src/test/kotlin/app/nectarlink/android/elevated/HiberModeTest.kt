// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** What the helper asks of the freezer of Transsion's phones, and what it gives back (#1784). */
class HiberModeTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var note: File
    private var uid: Int? = 10294

    /** The phone's mode for each uid; null for a phone without Hiber. */
    private var modes: MutableMap<Int, Int>? = mutableMapOf()
    private val ran = mutableListOf<String>()

    @Before
    fun setUp() {
        note = File(folder.root, "note")
    }

    private fun hiber() = HiberMode(uid = { uid }, run = ::phone, note = note)

    private fun phone(command: List<String>): String? {
        ran += command.joinToString(" ")
        val modes = modes ?: return "No services match: hiber\nUse -h for help."
        val of = command[4].toInt()
        if (command[3] == "set_app_mode") modes[of] = command[5].toInt()
        return "mode=${modes[of] ?: HiberMode.AUTO_FREEZE}\n"
    }

    @Test
    fun exemptsWithTheCommandThatWorked() {
        assertEquals(Hiber.Answer.SET, hiber().exempt())
        assertTrue("dumpsys activity hiber set_app_mode 10294 1" in ran)
        assertEquals(mapOf(10294 to 1), modes)
        assertEquals(Hiber.Answer.ALREADY, hiber().exempt())
    }

    @Test
    fun givesBackWhatItSet() {
        hiber().exempt()
        // Another helper, after a restart or an update of the app.
        assertTrue(hiber().ours)
        assertTrue(hiber().giveBack())
        assertEquals(mapOf(10294 to 2), modes)
        assertFalse(hiber().ours)
    }

    @Test
    fun whatTheUserSetStays() {
        modes!![10294] = 1
        assertEquals(Hiber.Answer.ALREADY, hiber().exempt())
        assertFalse(hiber().ours)
        ran.clear()
        assertTrue(hiber().giveBack())
        assertEquals(emptyList<String>(), ran)
        assertEquals(mapOf(10294 to 1), modes)
    }

    @Test
    fun installedAnewItHasAnotherUid() {
        hiber().exempt()
        uid = 10301
        ran.clear()
        // The old uid may be another app's by now.
        assertTrue(hiber().giveBack())
        assertEquals(emptyList<String>(), ran)
        assertEquals(Hiber.Answer.SET, hiber().exempt())
        assertEquals(1, modes!![10301])
    }

    @Test
    fun aPhoneWithoutItIsLeftAsItIs() {
        modes = null
        assertEquals(Hiber.Answer.NONE, hiber().exempt())
        assertFalse(hiber().ours)
    }

    @Test
    fun nothingRunsWithoutAUid() {
        uid = null
        assertEquals(Hiber.Answer.NONE, hiber().exempt())
        assertEquals(emptyList<String>(), ran)
    }

    @Test
    fun aCommandThatHangsIsNoAnswer() {
        val hiber = HiberMode(uid = { uid }, run = { null }, note = note)
        assertEquals(Hiber.Answer.NONE, hiber.exempt())
        // And what an earlier helper set stays noted until the phone says it's given back.
        note.writeText("10294\n")
        assertFalse(hiber.giveBack())
        assertTrue(hiber.ours)
    }

    @Test
    fun readsTheMode() {
        assertEquals(1, HiberMode.parseMode("mode=1\n"))
        assertEquals(2, HiberMode.parseMode("uid:10294 mode: 2"))
        assertNull(HiberMode.parseMode(""))
        assertNull(HiberMode.parseMode("usage: get_app_mode <uid>"))
        assertNull(HiberMode.parseMode("mode=1\nmode=2"))
    }

    @Test
    fun readsOnlyItsOwnUid() {
        val listed = "package:app.nectarlink.dev uid:10300\npackage:app.nectarlink uid:10294\n"
        assertEquals(10294, HiberMode.parseUid(listed, "app.nectarlink"))
        assertEquals(10300, HiberMode.parseUid(listed, "app.nectarlink.dev"))
        assertNull(HiberMode.parseUid("package:app.nectarlink.dev uid:10300", "app.nectarlink"))
        for (bad in listOf("1000", "0", "-10294", "1010294", "10294 1", "x")) {
            assertNull(bad, HiberMode.parseUid("package:app.nectarlink uid:$bad", "app.nectarlink"))
        }
    }
}
