// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A game's rumble on the phone: when the motor starts, changes and stops. */
@OptIn(ExperimentalCoroutinesApi::class)
class PadRumbleTest {
    @Test
    fun `the same strength again doesn't start it anew, and a PC that goes quiet stops it`() = runTest {
        val levels = MutableSharedFlow<Int>()
        val motor = mutableListOf<Int>()
        val playing = launch { playRumble(levels) { motor += it } }
        runCurrent()
        repeat(8) {
            levels.emit(200)
            delay(250)
        }
        assertEquals(listOf(200), motor)
        levels.emit(90)
        advanceTimeBy(RUMBLE_WITHOUT_NEWS_MS - 1)
        assertEquals(listOf(200, 90), motor)
        advanceTimeBy(2)
        assertEquals("no news for a second", listOf(200, 90, 0), motor)
        levels.emit(0)
        runCurrent()
        assertEquals("it's still already", listOf(200, 90, 0), motor)
        playing.cancel()
    }

    @Test
    fun `leaving in the middle of it stops it`() = runTest {
        val levels = MutableSharedFlow<Int>()
        val motor = mutableListOf<Int>()
        val playing = launch { playRumble(levels) { motor += it } }
        runCurrent()
        levels.emit(255)
        runCurrent()
        playing.cancel()
        runCurrent()
        assertEquals(listOf(255, 0), motor)
    }

    @Test
    fun `one motor stands for both, and the light one is felt less`() {
        assertEquals(255, PadRumble("pc", 255, 255).level)
        assertEquals(170, PadRumble("pc", 0, 255).level)
        assertEquals(120, PadRumble("pc", 120, 150).level)
        assertEquals(0, PadRumble("pc", 0, 0).level)
    }

    @Test
    fun `a motor without strengths rests longer the weaker it is`() {
        assertEquals(40L to 0L, rumblePulse(255))
        val weak = rumblePulse(1)
        assertTrue("$weak", weak.first >= 10 && weak.second > rumblePulse(128).second)
    }
}
