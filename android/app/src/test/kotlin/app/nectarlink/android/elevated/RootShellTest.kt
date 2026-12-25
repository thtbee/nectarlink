// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.RootShell.Answer
import app.nectarlink.android.elevated.RootShell.Choice
import app.nectarlink.android.elevated.RootShell.Form
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RootShellTest {
    private val shellWithGroups = Answer(0, "nl-uid:2000\nnl-groups:2000 1004 1007 1011 1015 1028 1078 1079 3001 3002 3003 3006 3009 3011 3012\n", "")
    private val shellAlone = Answer(0, "nl-uid:2000\nnl-groups:2000\n", "")

    /** A root manager that answers each form as [answers] says, and remembers what it was asked. */
    private class Su(val answers: (List<String>) -> Answer?) {
        val asked = mutableListOf<List<String>>()
        fun run(su: List<String>): Answer? = answers(su).also { asked += su }
    }

    private fun isWithGroups(su: List<String>) = "-G" in su

    @Test
    fun theFormsAskForTheShellUserWithAndWithoutItsGroups() {
        val withGroups = RootShell.args("su", Form.WithGroups)
        assertEquals(listOf("su", "-g", "2000"), withGroups.take(3))
        assertEquals("2000", withGroups.last())
        assertTrue("inet is among the groups", listOf("-G", "3003").let { pair -> withGroups.windowed(2).any { it == pair } })
        assertEquals(RootShell.SHELL_GROUPS.size, withGroups.count { it == "-G" })
        assertEquals(listOf("/sbin/su", "2000"), RootShell.args("/sbin/su", Form.Plain))
        assertEquals(listOf(Form.WithGroups, Form.Plain), Form.entries)
    }

    @Test
    fun theSuOnThePathComesFirstThenTheOnesThatExist() {
        assertEquals(listOf("su", "/debug_ramdisk/su"), RootShell.binaries { it == "/debug_ramdisk/su" })
        assertEquals(listOf("su"), RootShell.binaries { false })
    }

    @Test
    fun warningsAroundTheAnswerDontSpoilIt() {
        val noisy = Answer(
            0,
            "WARNING: linker: something odd\nnl-uid:2000\n\nnl-groups:2000 3003\n",
            "tmp-mksh: can't find tty fd\n",
        )
        val probe = RootShell.probe(Form.WithGroups, RootShell.args("su", Form.WithGroups), noisy)
        assertEquals("2000", probe.uid)
        assertEquals(listOf("2000", "3003"), probe.groups)
        assertTrue(probe.settled)
    }

    @Test
    fun aRootManagerWithoutGroupOptionsSaysWhy() {
        val old = Answer(2, "", "su: invalid option -- 'g'\nUsage: su [options] [-] [user [argument...]]\n")
        val probe = RootShell.probe(Form.WithGroups, RootShell.args("su", Form.WithGroups), old)
        assertEquals(null, probe.uid)
        assertFalse(probe.settled)
        assertEquals("exit 2: su: invalid option -- 'g'", probe.why)
    }

    @Test
    fun suThatCouldntRunOrDidntAnswerInTimeIsNoAnswer() {
        val su = RootShell.args("su", Form.Plain)
        assertEquals("couldn't be run", RootShell.probe(Form.Plain, su, null).why)
        val late = RootShell.probe(Form.Plain, su, Answer(null, "", ""))
        assertEquals(null, late.uid)
        assertTrue(late.why, late.why.startsWith("no answer in time"))
    }

    @Test
    fun magisk26GivesTheShellUserItsGroupsAndNothingElseIsTried() {
        val su = Su { shellWithGroups }
        val (choice, probes) = RootShell.find(listOf("su", "/system/bin/su"), su::run)
        assertEquals(Choice.Use(Form.WithGroups, RootShell.args("su", Form.WithGroups), inet = true), choice)
        assertEquals(1, su.asked.size)
        assertEquals(1, probes.size)
    }

    /** #1250: Magisk before 26 doesn't take -g or -G, and its plain su 2000 leaves the shell user no groups. */
    @Test
    fun olderMagiskFallsBackToPlainSuAndSaysItHasNoGroups() {
        val su = Su { if (isWithGroups(it)) Answer(2, "", "su: invalid option -- 'g'") else shellAlone }
        val (choice, probes) = RootShell.find(listOf("su", "/system/bin/su"), su::run)
        assertEquals(Choice.Use(Form.Plain, listOf("su", "2000"), inet = false), choice)
        assertEquals(listOf(Form.WithGroups, Form.Plain), probes.map { it.form })
        assertTrue(probes[1].why, probes[1].why.contains("without its groups"))
        // The same root manager: its other copies aren't asked.
        assertTrue(su.asked.all { it.first() == "su" })
    }

    @Test
    fun aSuOffThePathIsFoundWhereTheRootManagerPutIt() {
        val su = Su { if (it.first() == "su") null else shellWithGroups }
        val (choice, _) = RootShell.find(listOf("su", "/debug_ramdisk/su"), su::run)
        assertEquals(Choice.Use(Form.WithGroups, RootShell.args("/debug_ramdisk/su", Form.WithGroups), inet = true), choice)
    }

    @Test
    fun rootNotAllowedIsNotAllowedAndOtherCopiesArentAsked() {
        val su = Su { Answer(1, "", "Permission denied") }
        val (choice, probes) = RootShell.find(listOf("su", "/system/bin/su"), su::run)
        assertEquals(Choice.NotAllowed, choice)
        assertEquals(2, probes.size)
        assertTrue(su.asked.all { it.first() == "su" })
    }

    @Test
    fun noAnswerInTimeAsksNoMoreSoThePromptDoesntComeBack() {
        val su = Su { Answer(null, "", "") }
        val (choice, _) = RootShell.find(listOf("su", "/system/bin/su"), su::run)
        assertEquals(Choice.NotAllowed, choice)
        assertEquals(1, su.asked.size)
    }

    @Test
    fun noSuAnywhereIsNotAllowed() {
        val (choice, probes) = RootShell.find(listOf("su", "/sbin/su")) { null }
        assertEquals(Choice.NotAllowed, choice)
        assertTrue(probes.all { it.why == "couldn't be run" })
    }

    @Test
    fun aRootManagerThatIgnoresTheUserIsNotTheShellUser() {
        val su = Su { Answer(0, "nl-uid:0\nnl-groups:0\n", "") }
        val (choice, _) = RootShell.find(listOf("su"), su::run)
        assertEquals(Choice.NotShell("0"), choice)
    }

    @Test
    fun theShellUserWithItsGroupsWinsOverOneWithout() {
        val probes = listOf(
            RootShell.probe(Form.WithGroups, RootShell.args("su", Form.WithGroups), shellAlone),
            RootShell.probe(Form.Plain, RootShell.args("su", Form.Plain), shellWithGroups),
        )
        assertEquals(Form.Plain, (RootShell.choose(probes) as Choice.Use).form)
        assertEquals(Form.WithGroups, (RootShell.choose(probes.take(1)) as Choice.Use).form)
    }

    @Test
    fun aSocketItCouldntOpenWithoutGroupsIsTheRootManagersDoing() {
        val said = listOf("can't listen: java.net.SocketException: socket failed: EACCES (Permission denied)")
        assertTrue(RootShell.missingGroups(said, inet = false))
        assertFalse("with the groups, it's something else", RootShell.missingGroups(said, inet = true))
        assertFalse(RootShell.missingGroups(listOf("can't inject input: boom"), inet = false))
        assertFalse(RootShell.missingGroups(emptyList(), inet = false))
    }

    /** The helper's own words are what [RootShell.missingGroups] looks for. */
    @Test
    fun theHelperSaysItCouldntListenInTheWordsLookedFor() {
        val source = java.io.File("src/main/kotlin/app/nectarlink/android/elevated/InputServer.kt").readText()
        assertTrue(source.contains("fail(\"\${RootShell.CANT_LISTEN}: \$it\")"))
    }
}
