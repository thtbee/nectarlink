// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.OemBrand
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** When, how often and on which phones the helper keeps NectarLink unfrozen (#1784). */
class KeepUnfrozenTest {
    private class FakeFreezer(var works: Boolean = true) : Freezer {
        val calls = LinkedBlockingQueue<String>()

        override fun keep(pid: Int): Boolean {
            calls.add("keep $pid")
            return works
        }

        override fun letGo(pid: Int): Boolean {
            calls.add("let go $pid")
            return works
        }

        fun taken(): List<String> = mutableListOf<String>().also { calls.drainTo(it) }
    }

    private class FakeHiber(var answer: Hiber.Answer = Hiber.Answer.NONE) : Hiber {
        val calls = LinkedBlockingQueue<String>()
        override var ours = false

        override fun exempt(): Hiber.Answer {
            calls.add("exempt")
            if (answer == Hiber.Answer.SET) {
                ours = true
                answer = Hiber.Answer.ALREADY
                return Hiber.Answer.SET
            }
            return answer
        }

        override fun giveBack(): Boolean {
            calls.add("give back")
            ours = false
            return true
        }

        fun taken(): List<String> = mutableListOf<String>().also { calls.drainTo(it) }
    }

    private val freezer = FakeFreezer()
    private val hiber = FakeHiber()
    private var on: Boolean? = true
    private var time = 1_000_000L
    private val told = java.util.Collections.synchronizedList(mutableListOf<KeepUnfrozen.State>())

    // The tests set `wanted` and look themselves: `want` would start the thread that does.
    private fun keeper() = KeepUnfrozen(
        freezer,
        hiber,
        screenOn = { on },
        now = { time },
        tell = { told.add(it) },
        log = {},
    )

    /** Looks for [ms] as the helper's thread would on a phone that stays awake. */
    private fun KeepUnfrozen.lookFor(ms: Long) {
        val end = time + ms
        while (time < end) time += look() ?: return
    }

    @Test
    fun onlyTranssionsPhonesFromAndroid14() {
        for ((maker, brand) in listOf("TECNO MOBILE LIMITED" to "TECNO", "INFINIX" to "Infinix", "ITEL" to "itel")) {
            assertTrue(maker, KeepUnfrozen.phoneNeedsIt(BackgroundAccess.detectOem(maker, brand), 34))
        }
        assertTrue(KeepUnfrozen.phoneNeedsIt(OemBrand.TRANSSION, 36))
        // `am unfreeze` came with Android 14.
        assertFalse(KeepUnfrozen.phoneNeedsIt(OemBrand.TRANSSION, 33))
        for (other in OemBrand.entries - OemBrand.TRANSSION) assertFalse(other.name, KeepUnfrozen.phoneNeedsIt(other, 34))
    }

    @Test
    fun marksTheAppOnceWithTheScreenOn() {
        val keeper = keeper()
        keeper.wanted = 42
        keeper.lookFor(10 * 60_000L)
        assertEquals(listOf("keep 42"), freezer.taken())
    }

    @Test
    fun asksEveryTenSecondsWithTheScreenOff() {
        val keeper = keeper()
        keeper.wanted = 42
        keeper.lookFor(60_000L)
        freezer.taken()
        on = false
        keeper.lookFor(60_000L)
        assertEquals(List(6) { "keep 42" }, freezer.taken())
        on = true
        keeper.lookFor(60_000L)
        assertEquals(emptyList<String>(), freezer.taken())
    }

    @Test
    fun noticesTheScreenGoingOffBeforeTheFreezerComes() {
        val keeper = keeper()
        keeper.wanted = 42
        keeper.lookFor(60_000L)
        freezer.taken()
        // Off right after a look.
        on = false
        val off = time
        time += KeepUnfrozen.LOOK_ON_MS
        keeper.look()
        assertEquals(listOf("keep 42"), freezer.taken())
        assertTrue(time - off < 14_000L)
    }

    @Test
    fun asksSoonAfterThePhoneSlept() {
        val keeper = keeper()
        keeper.wanted = 42
        on = false
        keeper.look()
        freezer.taken()
        // A minute asleep counts, though the thread's own wait stood still.
        time += 60_000L
        assertEquals(KeepUnfrozen.LOOK_OFF_MS, keeper.look())
        assertEquals(listOf("keep 42"), freezer.taken())
    }

    @Test
    fun aScreenThatCantSayCountsAsOff() {
        val keeper = keeper()
        keeper.wanted = 42
        on = null
        keeper.lookFor(20_000L)
        assertEquals(2, freezer.taken().size)
    }

    @Test
    fun letsGoWhenNoLongerWanted() {
        val keeper = keeper()
        on = false
        keeper.wanted = 42
        keeper.look()
        keeper.wanted = 0
        assertNull(keeper.look())
        time += 60_000L
        assertNull(keeper.look())
        assertEquals(listOf("keep 42", "let go 42"), freezer.taken())
    }

    @Test
    fun marksANewProcessAtOnce() {
        val keeper = keeper()
        keeper.wanted = 42
        keeper.look()
        time += 1_000L
        keeper.wanted = 43
        keeper.look()
        assertEquals(listOf("keep 42", "keep 43"), freezer.taken())
    }

    @Test
    fun givesUpOnAPhoneThatDoesntTakeItUntilTheAppConnectsAgain() {
        freezer.works = false
        val keeper = keeper()
        keeper.wanted = 42
        keeper.lookFor(10 * 60_000L)
        assertEquals(List(KeepUnfrozen.MAX_MISSES) { "keep 42" }, freezer.taken())
        assertNull(keeper.look())
        assertEquals(listOf(KeepUnfrozen.State.HIBER_NONE, KeepUnfrozen.State.ANDROID_REFUSED), told)
        // Nothing was marked, so there's nothing to let go of.
        keeper.wanted = 0
        assertNull(keeper.look())
        assertEquals(emptyList<String>(), freezer.taken())
        freezer.works = true
        keeper.wanted = 43
        keeper.look()
        assertEquals(listOf("keep 43"), freezer.taken())
    }

    @Test
    fun oneMissIsTriedAgain() {
        freezer.works = false
        val keeper = keeper()
        keeper.wanted = 42
        keeper.look()
        freezer.works = true
        keeper.lookFor(60_000L)
        assertEquals(List(2) { "keep 42" }, freezer.taken())
    }

    @Test
    fun itsThreadStartsAndLetsGoWhenTold() {
        val keeper = keeper()
        keeper.want(0)
        keeper.want(42)
        assertEquals("keep 42", freezer.calls.poll(5, TimeUnit.SECONDS))
        // Told again, as each settings change does: nothing new.
        keeper.want(42)
        keeper.want(0)
        assertEquals("let go 42", freezer.calls.poll(5, TimeUnit.SECONDS))
        keeper.want(43)
        assertEquals("keep 43", freezer.calls.poll(5, TimeUnit.SECONDS))
        keeper.want(0)
        assertEquals("let go 43", freezer.calls.poll(5, TimeUnit.SECONDS))
    }

    @Test
    fun aFreezerThatHeedsIsAskedInsteadOfAndroid() {
        hiber.answer = Hiber.Answer.SET
        val keeper = keeper()
        keeper.wanted = 42
        keeper.lookFor(60_000L)
        assertEquals(listOf("exempt"), hiber.taken())
        on = false
        keeper.lookFor(10 * 60_000L)
        // Marked once for Android's own freezer, and no asking every ten seconds.
        assertEquals(listOf("keep 42"), freezer.taken())
        // Looked at once more as the screen went off, which is nothing new to tell.
        assertEquals(listOf("exempt"), hiber.taken())
        assertEquals(listOf(KeepUnfrozen.State.ANDROID_ASKED, KeepUnfrozen.State.HIBER_SET), told)
    }

    @Test
    fun aFreezerThatForgotIsAskedAgainWhenTheScreenGoesOff() {
        hiber.answer = Hiber.Answer.ALREADY
        val keeper = keeper()
        keeper.wanted = 42
        keeper.lookFor(60_000L)
        hiber.answer = Hiber.Answer.SET
        on = false
        keeper.lookFor(60_000L)
        assertEquals(
            listOf(KeepUnfrozen.State.ANDROID_ASKED, KeepUnfrozen.State.HIBER_ALREADY, KeepUnfrozen.State.HIBER_SET),
            told,
        )
    }

    @Test
    fun androidIsAskedAgainOnceTheFreezerNoLongerHeeds() {
        hiber.answer = Hiber.Answer.ALREADY
        val keeper = keeper()
        keeper.wanted = 42
        keeper.lookFor(60_000L)
        freezer.taken()
        hiber.answer = Hiber.Answer.NONE
        on = false
        keeper.lookFor(60_000L)
        assertTrue(freezer.taken().size >= 5)
        assertEquals(KeepUnfrozen.State.HIBER_NONE, told.last())
    }

    @Test
    fun aPhoneWithoutTheFreezerIsntAskedForever() {
        val keeper = keeper()
        keeper.wanted = 42
        repeat(10) {
            on = true
            keeper.lookFor(20_000L)
            on = false
            keeper.lookFor(20_000L)
        }
        assertEquals(KeepUnfrozen.MAX_MISSES, hiber.taken().size)
        assertEquals(1, told.count { it == KeepUnfrozen.State.HIBER_NONE })
    }

    @Test
    fun theFreezerGetsNectarLinkBackOnlyWhenTheAppSaysSo() {
        hiber.answer = Hiber.Answer.SET
        val keeper = keeper()
        keeper.want(42)
        assertEquals("exempt", hiber.calls.poll(5, TimeUnit.SECONDS))
        // Its connection ended, as when it's updated or the phone closed it.
        keeper.appGone()
        assertEquals("let go 42", generateSequence { freezer.calls.poll(5, TimeUnit.SECONDS) }.first { it != "keep 42" })
        assertNull(hiber.calls.poll(200, TimeUnit.MILLISECONDS))
        // Then it says it isn't meant to stay connected.
        keeper.want(0)
        assertEquals("give back", hiber.calls.poll(5, TimeUnit.SECONDS))
    }

    @Test
    fun whatAnEarlierHelperLeftIsGivenBackToo() {
        val keeper = keeper()
        hiber.ours = true
        keeper.want(0)
        assertEquals("give back", hiber.calls.poll(5, TimeUnit.SECONDS))
    }

    @Test
    fun turningElevatedOffGivesBackAtOnce() {
        val keeper = keeper()
        hiber.ours = true
        assertTrue(keeper.giveBackNow())
        assertEquals(listOf("give back"), hiber.taken())
        assertEquals(listOf(KeepUnfrozen.State.HIBER_GIVEN_BACK), told)
        // The user's own setting isn't touched.
        assertTrue(keeper.giveBackNow())
        assertEquals(emptyList<String>(), hiber.taken())
    }

    @Test
    fun everyStateIsAWordTheActivityLogTakes() {
        for (state in KeepUnfrozen.State.entries) {
            assertTrue(state.word, Regex("[a-z0-9_]{1,32}").matches(state.word))
            assertEquals(state, KeepUnfrozen.State.of(state.word))
        }
        assertNull(KeepUnfrozen.State.of("anything else"))
    }

    @Test
    fun theCommandIsTheOneThatWorked() {
        assertArrayEquals(arrayOf("unfreeze", "--sticky", "app.nectarlink"), ShellFreezer.arguments("app.nectarlink", sticky = true))
        assertArrayEquals(arrayOf("unfreeze", "42"), ShellFreezer.arguments("42", sticky = false))
    }

    @Test
    fun theLineSaysWhichProcess() {
        assertEquals("AW 42", InputServer.stayAwakeLine(42))
        assertEquals("AW 0", InputServer.stayAwakeLine(0))
        assertEquals(42, InputServer.parseStayAwake("42"))
        assertEquals(0, InputServer.parseStayAwake("0"))
        assertEquals(0, InputServer.parseStayAwake("-7"))
        assertEquals(0, InputServer.parseStayAwake("x"))
    }
}
