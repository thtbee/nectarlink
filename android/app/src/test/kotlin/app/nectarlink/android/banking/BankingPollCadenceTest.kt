// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BankingPollCadenceTest {
    private val pollMs = 800L
    private val idleMs = 15_000L

    @Test
    fun screenOffWithNothingPausedWaitsOnlyForTheScreen() = runBlocking {
        assertNull(bankingPollWaitMs(false, true, paused = false, pollMs = pollMs, idleMs = idleMs))
        assertEquals(pollMs, bankingPollWaitMs(true, true, paused = false, pollMs = pollMs, idleMs = idleMs))
        val wake = Channel<Unit>(Channel.CONFLATED)
        val waiting = async(start = CoroutineStart.UNDISPATCHED) { awaitScreenWake(null, wake) }
        assertFalse(waiting.isCompleted)
        wake.trySend(Unit)
        assertTrue(waiting.await())
        assertTrue(wake.tryReceive().isFailure)
    }

    @Test
    fun screenOffWhilePausedKeepsTheIdleWaitSoThePauseStillEnds() = runBlocking {
        assertEquals(idleMs, bankingPollWaitMs(false, true, paused = true, pollMs = pollMs, idleMs = idleMs))
        assertEquals(pollMs, bankingPollWaitMs(true, true, paused = true, pollMs = pollMs, idleMs = idleMs))
        val wake = Channel<Unit>(Channel.CONFLATED)
        val waiting = async(start = CoroutineStart.UNDISPATCHED) { awaitScreenWake(idleMs, wake) }
        assertFalse(waiting.isCompleted)
        wake.trySend(Unit)
        assertTrue(waiting.await())
    }

    @Test
    fun aScreenReturnBeforeTheWaitStillEndsIt() = runBlocking {
        val wake = Channel<Unit>(Channel.CONFLATED)
        wake.trySend(Unit)
        assertTrue(withTimeout(1_000L) { awaitScreenWake(null, wake) })
    }

    @Test
    fun receiverFailureKeepsTheShortPollAndTimeoutDoesNotReportAWake() = runBlocking {
        for (paused in listOf(false, true)) {
            assertEquals(pollMs, bankingPollWaitMs(false, false, paused = paused, pollMs = pollMs, idleMs = idleMs))
            assertEquals(pollMs, bankingPollWaitMs(true, false, paused = paused, pollMs = pollMs, idleMs = idleMs))
        }
        assertFalse(awaitScreenWake(1L, Channel(Channel.CONFLATED)))
    }

    @Test
    fun readyWaitWakesOnObserverOrElevatedOrScreenAndAlwaysUnregisters() = runBlocking {
        var unregistered = 0
        var triggerObserver: (() -> Unit)? = null
        val screen = Channel<Unit>(Channel.CONFLATED)
        val elevated = MutableSharedFlow<Unit>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

        // Already ready after registering: returns without waiting and still unregisters.
        awaitWakeEvent(
            ready = { true },
            register = { triggerObserver = it },
            unregister = { unregistered++ },
            screenWake = screen,
            elevatedChanges = elevated,
        )
        assertEquals(1, unregistered)

        // Observer callback (e.g. AppOpsManager / SharedPreferences) ends the wait.
        val byObserver = async(start = CoroutineStart.UNDISPATCHED) {
            awaitWakeEvent(
                ready = { false },
                register = { triggerObserver = it },
                unregister = { unregistered++ },
                screenWake = screen,
                elevatedChanges = elevated,
            )
        }
        assertFalse(byObserver.isCompleted)
        triggerObserver!!.invoke()
        byObserver.await()
        assertEquals(2, unregistered)

        // Elevated change ends the wait.
        val byElevated = async(start = CoroutineStart.UNDISPATCHED) {
            awaitWakeEvent(
                ready = { false },
                register = {},
                unregister = { unregistered++ },
                screenWake = screen,
                elevatedChanges = elevated,
            )
        }
        assertFalse(byElevated.isCompleted)
        assertTrue(elevated.tryEmit(Unit))
        byElevated.await()
        assertEquals(3, unregistered)

        // Screen wake ends the wait.
        val byScreen = async(start = CoroutineStart.UNDISPATCHED) {
            awaitWakeEvent(
                ready = { false },
                register = {},
                unregister = { unregistered++ },
                screenWake = screen,
                elevatedChanges = elevated,
            )
        }
        assertFalse(byScreen.isCompleted)
        screen.trySend(Unit)
        byScreen.await()
        assertEquals(4, unregistered)

        // Cancellation (Service.onDestroy) still runs unregister in finally.
        val cancelled = async(start = CoroutineStart.UNDISPATCHED) {
            awaitWakeEvent(
                ready = { false },
                register = {},
                unregister = { unregistered++ },
                screenWake = screen,
                elevatedChanges = elevated,
            )
        }
        assertFalse(cancelled.isCompleted)
        cancelled.cancel()
        runCatching { cancelled.await() }
        assertEquals(5, unregistered)
    }

    @Test
    fun readyWaitWakesOnElevatedStateTransitionWithoutWakingOnInitialState() = runBlocking {
        var unregistered = 0
        val screen = Channel<Unit>(Channel.CONFLATED)
        val changes = MutableSharedFlow<Unit>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)
        val state = MutableStateFlow("Waiting")

        val waiting = async(start = CoroutineStart.UNDISPATCHED) {
            awaitWakeEvent(
                ready = { false },
                register = {},
                unregister = { unregistered++ },
                screenWake = screen,
                elevatedChanges = changes,
                elevatedState = state,
            )
        }
        assertFalse(waiting.isCompleted)
        state.value = "Running"
        withTimeout(5_000L) { waiting.await() }
        assertEquals(1, unregistered)
    }

    @Test
    fun readyWaitTimeoutAppliesOnlyWhenScreenOnOrWakeUnavailable() = runBlocking {
        val fallbackMs = 180_000L
        assertEquals(fallbackMs, bankingReadyTimeoutMs(screenInteractive = true, wakeAvailable = true, fallbackMs))
        assertNull(bankingReadyTimeoutMs(screenInteractive = false, wakeAvailable = true, fallbackMs))
        assertEquals(fallbackMs, bankingReadyTimeoutMs(screenInteractive = false, wakeAvailable = false, fallbackMs))
        assertEquals(fallbackMs, bankingReadyTimeoutMs(screenInteractive = true, wakeAvailable = false, fallbackMs))

        var unregistered = 0
        val screen = Channel<Unit>(Channel.CONFLATED)
        val elevated = MutableSharedFlow<Unit>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

        // Screen-on fallback timeout expires cleanly and still unregisters.
        awaitWakeEvent(
            ready = { false },
            register = {},
            unregister = { unregistered++ },
            screenWake = screen,
            elevatedChanges = elevated,
            timeoutMs = 1L,
        )
        assertEquals(1, unregistered)

        // Event arriving before a long fallback timeout wakes immediately.
        val earlyWake = async(start = CoroutineStart.UNDISPATCHED) {
            awaitWakeEvent(
                ready = { false },
                register = {},
                unregister = { unregistered++ },
                screenWake = screen,
                elevatedChanges = elevated,
                timeoutMs = fallbackMs,
            )
        }
        assertFalse(earlyWake.isCompleted)
        assertTrue(elevated.tryEmit(Unit))
        earlyWake.await()
        assertEquals(2, unregistered)
    }
}
