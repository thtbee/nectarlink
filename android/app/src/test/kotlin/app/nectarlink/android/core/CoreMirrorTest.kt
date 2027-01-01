// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.NoHandle
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** [CoreMirror]'s requests belong to one run: none without a run, and a stopped run's never reach the next. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CoreMirrorTest {

    private val host = FakeCoreHost(RuntimeEnvironment.getApplication())
    private val remoteOps = mutableListOf<suspend (NectarlinkNode) -> Unit>()
    private val captureFailed = MutableStateFlow<String?>(null)
    private val secureScreen = MutableStateFlow<Core.PcMirrorSecureScreenState?>(null)
    private val cleared = mutableListOf<String>()
    private val mirror = mirror(answerMs = 60_000)

    private fun mirror(answerMs: Long, turnMs: Long = 60_000, numbers: Boolean = true) = CoreMirror(
        host,
        lock = Any(),
        remoteOp = { remoteOps += it },
        captureFailed = captureFailed,
        secureScreen = secureScreen,
        clearVideo = { cleared += it },
        answerMs = answerMs,
        turnMs = turnMs,
        numbers = { numbers },
    )

    private fun start(id: String = PC, byPerson: Boolean = true, on: CoreMirror = mirror): Job? = on.startPcMirror(
        id,
        maxSize = 1280,
        fps = 30,
        bitrate = 4_000_000,
        watch = null,
        display = null,
        clearCachedVideo = true,
        sound = false,
        window = null,
        camera = false,
        byPerson = byPerson,
    )

    @Test
    fun onlyAnErrorNoPictureCanFollowIsAFailure() {
        fun may(e: NectarlinkException, camera: Boolean = false, watching: Boolean = false, window: Boolean = false) =
            startMayStillCome(e, camera, watching, window)
        // The PC asks its user about its screen, a window and its webcam, not about a player.
        assertTrue(may(NectarlinkException.Denied()))
        assertTrue(may(NectarlinkException.Denied(), window = true))
        assertTrue(may(NectarlinkException.Denied(), camera = true))
        assertFalse(may(NectarlinkException.Denied(), watching = true))
        assertTrue(may(NectarlinkException.Offline()))
        assertFalse(may(NectarlinkException.Offline(), camera = true))
        assertFalse(may(NectarlinkException.Offline(), window = true))
        assertFalse(may(NectarlinkException.Unsupported()))
    }

    @Test
    fun whileThePcAsksNothingHasFailedAndNothingAsksAgain() {
        host.startRun()
        start()
        mirror.awaitAnswer(PC)
        assertEquals(CoreMirror.Held(PC, CoreMirror.Why.ASKING), mirror.held.value)
        assertNull(captureFailed.value)
        // The view comes back after a turn of the phone.
        mirror.stopPcMirror(PC)
        assertNull(start(byPerson = false))
        assertNull(captureFailed.value)
        // Allowed: the picture is there.
        mirror.shows(PC)
        assertNull(mirror.held.value)
        // Nor is an answer waited for any more, or this would.
        host.settle()
        assertNull(captureFailed.value)
    }

    /** Writes down what a PC is asked and told. */
    private class Told : NectarlinkNode(NoHandle) {
        val got = java.util.concurrent.CopyOnWriteArrayList<String>()

        override suspend fun startPcMirror(
            pcId: String, maxSize: UInt, fps: UInt, bitrate: UInt, watch: String?, display: UInt?, sound: Boolean, window: String?, camera: Boolean,
        ) {
            got += if (camera) "webcam" else "screen"
        }

        override suspend fun stopPcMirror(pcId: String) {
            got += "stop"
        }
    }

    private fun until(what: String, holds: () -> Boolean) {
        val end = System.nanoTime() + 10_000_000_000L
        while (!holds()) {
            assertTrue(what, System.nanoTime() < end)
            Thread.sleep(5)
        }
    }

    @Test
    fun aPcWithoutNumbersHearsTheStopAtOnce() {
        val told = Told()
        host.node = told
        val mirror = mirror(answerMs = 60_000, numbers = false)
        host.startRun()
        start(on = mirror)
        mirror.awaitAnswer(PC)
        mirror.stopPcMirror(PC)
        // Not settle(): that would sit out the whole wait.
        until("the PC hears it") { told.got == listOf("screen", "stop") }
        // It keeps its question, and this phone waits on for the answer, as with every version so far.
        assertEquals(CoreMirror.Held(PC, CoreMirror.Why.ASKING), mirror.held.value)
    }

    @Test
    fun anotherViewTakesTheQuestionBackBeforeItAsks() {
        val told = Told()
        host.node = told
        host.startRun()
        start()
        mirror.awaitAnswer(PC)
        mirror.stopPcMirror(PC)
        assertNull("the same view, back after a turn", start(byPerson = false))
        mirror.stopPcMirror(PC)
        assertNotNull(start())
        until("the stop goes first") { told.got == listOf("screen", "stop", "screen") }
    }

    @Test
    fun aViewThatStaysAwayTakesItsQuestionBack() {
        val mirror = mirror(answerMs = 60_000, turnMs = 20)
        host.startRun()
        start(on = mirror)
        mirror.awaitAnswer(PC)
        mirror.stopPcMirror(PC)
        assertEquals("it may only have turned", CoreMirror.Held(PC, CoreMirror.Why.ASKING), mirror.held.value)
        host.settle()
        assertNull(mirror.held.value)
        // Back later, it asks anew: the question on the PC is gone.
        assertNotNull(start(byPerson = false, on = mirror))
    }

    @Test
    fun aNoShowsAlsoWhenItIsHereBeforeTheAnswerToTheRequest() {
        host.startRun()
        start()
        host.settle()
        mirror.refusedThere(PC)
        mirror.awaitAnswer(PC)
        assertEquals(CoreMirror.Held(PC, CoreMirror.Why.REFUSED), mirror.held.value)
        assertEquals(PC, captureFailed.value)
        // Not asked again by itself, only by somebody here.
        assertNull(start(byPerson = false))
        assertNotNull(start())
        assertNull(mirror.held.value)
        mirror.refusedThere("other")
        assertNull("another PC's answer is about nothing here", mirror.held.value)
    }

    @Test
    fun aPcWithoutAMonitorForThisPhoneIsAskedAgainOnlyBySomebody() {
        host.startRun()
        start()
        mirror.noMonitorThere("other")
        assertNull("another PC's answer is about nothing here", mirror.held.value)
        mirror.noMonitorThere(PC)
        assertEquals(CoreMirror.Held(PC, CoreMirror.Why.NO_MONITOR), mirror.held.value)
        assertEquals(PC, captureFailed.value)
        // The phone turned.
        assertNull(start(byPerson = false))
        assertNotNull(start())
        assertNull(mirror.held.value)
    }

    @Test
    fun aPcThatNeverSaysHowItEndedCountsAsANo() {
        val mirror = mirror(answerMs = 20)
        host.startRun()
        start(on = mirror)
        mirror.awaitAnswer(PC)
        host.settle()
        assertEquals(CoreMirror.Held(PC, CoreMirror.Why.REFUSED), mirror.held.value)
        assertEquals(PC, captureFailed.value)
    }

    @Test
    fun aPcThatCannotShowItIsAFailureAndNoQuestion() {
        host.startRun()
        start()
        mirror.awaitAnswer(PC)
        mirror.failedThere(PC)
        host.settle()
        assertNull(mirror.held.value)
        assertEquals(PC, captureFailed.value)
    }

    @Test
    fun onlyAStopThereOrAnotherViewerIsAStop() {
        for (code in listOf("STOPPED", "IN_USE")) assertTrue(saysStopped(NectarlinkException.Internal("$code: another device sees this screen")))
        assertFalse(saysStopped(NectarlinkException.Internal("INTERNAL: STOPPED")))
        assertFalse(saysStopped(NectarlinkException.Denied()))
        assertFalse(saysStopped(NectarlinkException.Offline()))
    }

    @Test
    fun aStopForSomethingElseHoldsNothing() {
        // The PC closed its own window with this phone's screen, which is session 0 too.
        mirror.stoppedThere(PC)
        assertNull(mirror.held.value)
        start()
        mirror.stoppedThere("other")
        assertNull(mirror.held.value)
        mirror.stopPcMirror(PC)
        mirror.stoppedThere(PC)
        assertNull(mirror.held.value)
        assertNull(captureFailed.value)
    }

    @Test
    fun withNoRunUpARequestGoesNowhere() {
        assertNull(start())
        mirror.stopPcMirror(PC)
        host.settle()
        assertEquals(0, host.starts)
    }

    @Test
    fun aStopWithNoRunStillDropsWhatTheViewShows() {
        captureFailed.value = PC
        secureScreen.value = Core.PcMirrorSecureScreenState(PC, locked = false)

        mirror.stopPcMirror(PC)

        assertNull(captureFailed.value)
        assertNull(secureScreen.value)
        assertEquals(listOf(PC), cleared)
    }

    @Test
    fun aStoppedRunsRequestIsCancelledAndTheNextRunsRequestRunsOnItsOwn() {
        // The first run's request waits on a start that never finishes.
        host.startInProgress = CompletableDeferred()
        val firstRun = host.startRun()
        captureFailed.value = PC
        val stale = start()
        assertNotNull(stale)

        // stop(): the run is cancelled, then its requests are forgotten under the lock.
        runBlocking { firstRun.cancelAndJoin() }
        mirror.forgetRequests()
        host.runScope = null
        assertTrue(stale!!.isCancelled)

        // The next run: its start is done, and its first request waits on nothing old.
        host.startInProgress = null
        host.startRun()
        val fresh = start()
        host.settle()

        assertTrue(fresh!!.isCompleted)
        assertFalse(fresh.isCancelled)
        // Neither request reached a node: what the stale one would have cleared is still there.
        assertEquals(PC, captureFailed.value)
        assertEquals(emptyList<String>(), cleared)
        assertEquals(emptyList<String>(), host.messages)
    }

    @Test
    fun keyframesGoThroughTheRemoteInputQueue() {
        mirror.requestPcMirrorKeyframe(PC)
        assertEquals(1, remoteOps.size)
    }

    private companion object {
        const val PC = "pc"
    }
}
