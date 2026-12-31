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
    private var answer: suspend () -> PhoneScreenEnd? = { null }

    private fun TestScope.session() = PhoneScreenSession(
        scope = backgroundScope,
        overs = overs,
        askThere = {
            asks++
            answer()
        },
        leaveThere = { leaves++ },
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
