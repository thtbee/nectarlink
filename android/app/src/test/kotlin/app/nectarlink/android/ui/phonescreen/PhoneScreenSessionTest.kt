// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import app.nectarlink.android.ui.phonescreen.PhoneScreenSession.State
import app.nectarlink.core.PhoneScreenEnd
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

/** A look at another phone's screen, from asking to its end. */
@OptIn(ExperimentalCoroutinesApi::class)
class PhoneScreenSessionTest {
    private val overs = MutableSharedFlow<PhoneScreenEnd>(extraBufferCapacity = 8)
    private var asks = 0
    private var leaves = 0
    private var takes = true
    private var goesOut = true
    private var stillWanted: () -> Boolean = { false }
    private var answer: suspend () -> PhoneScreenEnd? = { null }

    private fun TestScope.session() = PhoneScreenSession(
        scope = backgroundScope,
        overs = overs,
        askThere = { wanted ->
            stillWanted = wanted
            if (goesOut) wanted()
            asks++
            answer()
        },
        leaveThere = { leaves++ },
        takesTouch = { takes },
    )

    @Test
    fun askedAllowedAndStoppedThere() = runTest(UnconfinedTestDispatcher()) {
        val session = session()
        session.ask()
        assertEquals(State.Asking, session.state.value)
        session.shows()
        assertEquals(State.Live, session.state.value)
        overs.emit(PhoneScreenEnd.STOPPED)
        assertEquals(State.Over(PhoneScreenEnd.STOPPED), session.state.value)
        assertEquals("nothing asks by itself", 1, asks)
        session.shows()
        assertEquals("a late picture doesn't bring it back", State.Over(PhoneScreenEnd.STOPPED), session.state.value)
        session.ask()
        assertEquals(State.Asking, session.state.value)
        assertEquals(2, asks)
    }

    @Test
    fun aNoSaysWhichOne() = runTest(UnconfinedTestDispatcher()) {
        for (why in PhoneScreenEnd.entries) {
            answer = { why }
            val session = session()
            session.ask()
            assertEquals(State.Over(why), session.state.value)
        }
    }

    /** Home, another app, or this device locked: the look is over, and coming back asks again. */
    @Test
    fun outOfSightItLeavesOnce() = runTest(UnconfinedTestDispatcher()) {
        val session = session()
        session.ask()
        session.shows()
        session.leave()
        session.leave()
        assertEquals(1, leaves)
        assertEquals(State.Over(PhoneScreenEnd.LEFT), session.state.value)
        overs.emit(PhoneScreenEnd.STOPPED)
        assertEquals("the first reason stays", State.Over(PhoneScreenEnd.LEFT), session.state.value)
        assertEquals(1, asks)
    }

    /** The shown phone keeps to what its question said, so what comes on there needs a new one. */
    @Test
    fun turnedOnThereItIsUsedFromTheNextQuestionOn() = runTest(UnconfinedTestDispatcher()) {
        takes = false
        val session = session()
        session.ask()
        session.shows()
        takes = true
        assertEquals("only seen, until it's asked again", false, session.usable.value)
        session.leave()
        session.ask()
        assertEquals(true, session.usable.value)
    }

    @Test
    fun aQuestionIsWantedUntilItsLeft() = runTest(UnconfinedTestDispatcher()) {
        val session = session()
        session.ask()
        val first = stillWanted
        assertEquals(true, first())
        session.leave()
        assertEquals(false, first())
        session.ask()
        assertEquals("the older one stays left", false, first())
        assertEquals(true, stillWanted())
    }

    /** The question before is taken back while the next one waits for its turn. */
    @Test
    fun whatEndsBeforeItGoesOutIsAnOlderOnes() = runTest(UnconfinedTestDispatcher()) {
        val session = session()
        session.ask()
        session.leave()
        goesOut = false
        session.ask()
        overs.emit(PhoneScreenEnd.LEFT)
        assertEquals(State.Asking, session.state.value)
        stillWanted()
        overs.emit(PhoneScreenEnd.STOPPED)
        assertEquals(State.Over(PhoneScreenEnd.STOPPED), session.state.value)
    }

    @Test
    fun anAnswerToAnOlderQuestionIsLate() = runTest(UnconfinedTestDispatcher()) {
        val slow = CompletableDeferred<PhoneScreenEnd?>()
        answer = { slow.await() }
        val session = session()
        session.ask()
        session.leave()
        answer = { null }
        session.ask()
        slow.complete(PhoneScreenEnd.BUSY)
        assertEquals(State.Asking, session.state.value)
    }
}
