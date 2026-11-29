// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.banking

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BankingPollCadenceTest {
    private val pollMs = 800L
    private val idleMs = 15_000L

    @Test
    fun screenOffIdlesWithAReceiverAndScreenReturnEndsTheWait() = runBlocking {
        assertEquals(idleMs, bankingPollWaitMs(false, true, pollMs, idleMs))
        assertEquals(pollMs, bankingPollWaitMs(true, true, pollMs, idleMs))
        val wake = Channel<Unit>(Channel.CONFLATED)
        val waiting = async(start = CoroutineStart.UNDISPATCHED) { awaitScreenWake(idleMs, wake) }
        assertFalse(waiting.isCompleted)
        wake.trySend(Unit)
        assertTrue(waiting.await())
        assertTrue(wake.tryReceive().isFailure)
    }

    @Test
    fun receiverFailureKeepsTheShortPollAndTimeoutDoesNotReportAWake() = runBlocking {
        assertEquals(pollMs, bankingPollWaitMs(false, false, pollMs, idleMs))
        assertEquals(pollMs, bankingPollWaitMs(true, false, pollMs, idleMs))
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
}
