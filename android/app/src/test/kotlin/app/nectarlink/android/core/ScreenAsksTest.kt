// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.PhoneScreenEnd
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

/** The order of questions for another phone's screen and of leaving them. */
@OptIn(ExperimentalCoroutinesApi::class)
class ScreenAsksTest {
    private val log = mutableListOf<String>()

    private fun TestScope.asks() = ScreenAsks(backgroundScope, UnconfinedTestDispatcher(testScheduler))

    @Test
    fun aQuestionSomeoneWaitsForStays() = runTest(UnconfinedTestDispatcher()) {
        assertEquals(null, asks().ask({ true }, { log += "asked"; null }, { log += "left" }))
        assertEquals(PhoneScreenEnd.BUSY, asks().ask({ true }, { PhoneScreenEnd.BUSY }, { log += "left" }))
        assertEquals(listOf("asked"), log)
    }

    /** Left while it was on its way out: the core had nothing to take back then. */
    @Test
    fun leftOnItsWayOutItIsTakenBackAlsoWhenItsScreenIsGone() = runTest(UnconfinedTestDispatcher()) {
        val asks = asks()
        val sent = CompletableDeferred<PhoneScreenEnd?>()
        var wanted = true
        val screen = launch { asks.ask({ wanted }, { sent.await() }, { log += "taken back" }) }
        wanted = false
        asks.leave { log += "left" }
        screen.cancel()
        assertEquals(listOf("left"), log)
        sent.complete(null)
        assertEquals(listOf("left", "taken back"), log)
    }

    @Test
    fun theNextQuestionWaitsUntilTheOneBeforeIsTakenBack() = runTest(UnconfinedTestDispatcher()) {
        val asks = asks()
        val sent = CompletableDeferred<PhoneScreenEnd?>()
        var wanted = true
        launch { asks.ask({ wanted }, { sent.await() }, { log += "taken back" }) }
        wanted = false
        launch { asks.ask({ true }, { log += "asked again"; null }, { log += "taken back too" }) }
        assertEquals(emptyList<String>(), log)
        sent.complete(null)
        assertEquals(listOf("taken back", "asked again"), log)
    }

    @Test
    fun leftWhileItWaitsItNeverGoesOut() = runTest(UnconfinedTestDispatcher()) {
        val asks = asks()
        val leaving = CompletableDeferred<Unit>()
        asks.leave { leaving.await() }
        var wanted = true
        launch { asks.ask({ wanted }, { log += "asked"; null }, { log += "taken back" }) }
        wanted = false
        leaving.complete(Unit)
        assertEquals(emptyList<String>(), log)
    }
}
