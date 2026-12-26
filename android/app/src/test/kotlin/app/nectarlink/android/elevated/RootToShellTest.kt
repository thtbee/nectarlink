// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.RootShell.Answer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** From a process that runs as root to a helper that is the shell user and nothing more. */
class RootToShellTest {
    private val apk = "/data/app/~~a1==/app.nectarlink-b2==/base.apk"
    private val token = "0123456789abcdef".repeat(3)
    private val allGroups = "2000 1004 1007 1011 1015 1028 1078 1079 3001 3002 3003 3006 3009 3011 3012"

    private fun says(uid: Int, groups: String, context: String) =
        Answer(0, "nl-uid:$uid\nnl-groups:$groups\nnl-context:$context\n", "")

    /** A phone where [plain] answers a way's arguments, and the shell's context can be had or not. */
    private class Phone(val shellContext: Boolean = true, val plain: (List<String>) -> Answer?) {
        val asked = mutableListOf<Pair<List<String>, String>>()

        fun run(args: List<String>, command: String): Answer? {
            asked += args to command
            val answer = plain(args)
            if (!command.startsWith("exec runcon ") || answer == null || answer.exit != 0) return answer
            if (!shellContext) return Answer(1, "", "runcon: Could not set context")
            return answer.copy(out = answer.out.replace(Regex("nl-context:.*"), "nl-context:${RootToShell.CONTEXT}"))
        }
    }

    private fun find(phone: Phone, vararg binaries: String) =
        RootToShell.find(RootToShell.ways(binaries.toList(), apk), phone::run)

    private fun isOwn(args: List<String>) = args.first() == "env"

    @Test
    fun aRootManagersSuGivesTheShellUserWithItsGroupsAndContext() {
        val phone = Phone { if ("-G" in it) says(2000, allGroups, "u:r:magisk:s0") else null }
        val (start, said) = find(phone, "su")
        assertTrue(start!!.inContext && start.inet)
        assertEquals(RootShell.args("su", RootShell.Form.WithGroups), start.way.args)
        assertEquals("nothing else is tried", 2, phone.asked.size)
        assertEquals(1, said.size)
    }

    @Test
    fun androidsOwnSuTakesTheGroupsInOneWordAndAtMostTen() {
        val way = RootToShell.ways(listOf("/system/xbin/su"), apk).single { it.args.size == 3 && it.args[2] == "sh" }
        val ids = way.args[1].split(',').map { it.toInt() }
        assertEquals(listOf(2000, 2000), ids.take(2))
        assertEquals("what its su takes", 10, ids.drop(2).size)
        assertTrue("sockets, gamepads and input", ids.containsAll(listOf(3003, 3011, 1004)))
        assertTrue(ids.all(RootToShell::isShells))
    }

    @Test
    fun withoutASuNectarLinkSwitchesTheUserItself() {
        val (start, _) = find(Phone { if (isOwn(it)) says(2000, allGroups, "u:r:su:s0") else null }, "su")
        assertEquals(ShellUser::class.java.name, start!!.way.args.last())
        assertTrue("CLASSPATH=$apk" in start.way.args)
        assertTrue(start.inContext)
    }

    @Test
    fun aWayThatKeepsAnythingOfRootsStartsNothing() {
        val root = "u:r:magisk:s0"
        for (kept in listOf(says(0, "0", root), says(2000, "2000 0 3003", root), says(2000, "2000 1000 3003", root), says(2000, "2000 3003 3005", root))) {
            val (start, said) = find(Phone { kept }, "su")
            assertNull(kept.out, start)
            assertTrue(said.all { "ran as uid" in it || "kept the groups" in it })
        }
        assertNull(find(Phone { Answer(1, "nl-uid:2000\nnl-groups:2000\n", "") }, "su").first)
        assertNull(find(Phone { Answer(null, "", "") }, "su").first)
        assertNull(find(Phone { null }, "su", "/sbin/su").first)
    }

    @Test
    fun aWayThatDoesntSayItsGroupsStartsNothing() {
        val context = "nl-context:u:r:magisk:s0\n"
        for (out in listOf("nl-uid:2000\nnl-groups:\n$context", "nl-uid:2000\nnl-groups: \n$context", "nl-uid:2000\n$context", "nl-uid:2000\nnl-groups:2000 shell\n$context")) {
            assertNull(out, RootToShell.who(Answer(0, out, "")))
            assertNull(out, find(Phone { Answer(0, out, "id: unknown option G") }, "su").first)
        }
    }

    @Test
    fun theOneWithTheShellsGroupsWinsOverAnEarlierOneWithout() {
        val phone = Phone { if (isOwn(it)) says(2000, "2000", "u:r:magisk:s0") else if (it.size == 2) says(2000, allGroups, "u:r:magisk:s0") else null }
        assertEquals(listOf("su", "2000"), find(phone, "su").first!!.way.args)
        // Without one, it's tried all the same: many kernels let the shell open sockets anyway.
        val bare = find(Phone { if (isOwn(it)) says(2000, "2000", "u:r:magisk:s0") else null }, "su").first
        assertFalse(bare!!.inet)
    }

    @Test
    fun aPhoneThatKeepsItsContextStillStartsTheHelper() {
        val (start, said) = find(Phone(shellContext = false) { says(2000, allGroups, "u:r:ksu:s0") }, "su")
        assertFalse(start!!.inContext)
        assertTrue(said.single().endsWith("u:r:ksu:s0"))
    }

    @Test
    fun theHelpersCommandLooksAgainWhoItIsAndRunsOnlyNectarLinksOwn() {
        val way = RootToShell.Way("su", listOf("su"))
        val there = RootToShell.helperCommand(RootToShell.Start(way, inContext = true, inet = true), apk, token)
        val here = RootToShell.helperCommand(RootToShell.Start(way, inContext = false, inet = true), apk, token)
        val helper = "test \"\$(id -u)\" = 2000 && CLASSPATH=$apk exec app_process /system/bin ${InputServer::class.java.name} $token ${InputServer.STAY}"
        assertEquals("trap \"\" HUP; $helper", here)
        assertEquals("trap \"\" HUP; exec runcon u:r:shell:s0 /system/bin/sh -c '$helper'", there)
        assertFalse("one pair of quotes around it", "'" in helper || "'" in RootToShell.WHO_AM_I)
        for ((badApk, badToken) in listOf("$apk'; reboot" to token, "$apk b" to token, apk to "x")) {
            assertTrue(runCatching { RootToShell.helperCommand(RootToShell.Start(way, true, true), badApk, badToken) }.isFailure)
        }
    }

    @Test
    fun readsTheGroupsAProcessHas() {
        assertEquals(listOf(1004, 3003), ShellUser.groups("Name:\tapp_process\nUid:\t0\t0\t0\t0\nGroups:\t1004 3003 \nNStgid:\t1\n"))
        assertEquals(emptyList<Int>(), ShellUser.groups("Groups:\t \n"))
        assertTrue("unknown isn't none", runCatching { ShellUser.groups("Name:\tx\n") }.isFailure)
        assertNotNull(RootToShell.tooMuch(null))
    }

    /** Kept by name, as `app_process` starts it (proguard-rules.pro). */
    @Test
    fun shellUserKeepsItsNameInReleaseBuilds() {
        val rules = java.io.File("proguard-rules.pro").readText()
        assertTrue(rules.contains("-keep class ${ShellUser::class.java.name} {"))
    }
}
