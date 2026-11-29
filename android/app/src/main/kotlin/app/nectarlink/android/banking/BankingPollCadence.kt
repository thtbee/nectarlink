// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.banking

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** A long screen-off wait needs a registered receiver that can end it. */
internal fun bankingPollWaitMs(screenInteractive: Boolean, wakeAvailable: Boolean, pollMs: Long, idleMs: Long): Long =
    if (screenInteractive || !wakeAvailable) pollMs else idleMs

/** Returns true when a screen return ended the wait. */
internal suspend fun awaitScreenWake(waitMs: Long, wake: Channel<Unit>): Boolean =
    withTimeoutOrNull(waitMs) { wake.receive(); true } ?: false

/**
 * Suspends until any wake source fires, after checking [ready] with
 * watchers already registered so a change right before registration is
 * never missed. Always invokes [unregister] in `finally`.
 */
internal suspend fun awaitWakeEvent(
    ready: () -> Boolean,
    register: (wake: () -> Unit) -> Unit,
    unregister: () -> Unit,
    screenWake: Channel<Unit>,
    elevatedChanges: Flow<Unit>,
) {
    val wake = Channel<Unit>(Channel.CONFLATED)
    try {
        register { wake.trySend(Unit) }
        coroutineScope {
            val elevatedJob = launch(start = CoroutineStart.UNDISPATCHED) {
                elevatedChanges.collect { wake.trySend(Unit) }
            }
            val screenJob = launch(start = CoroutineStart.UNDISPATCHED) {
                screenWake.receive()
                wake.trySend(Unit)
            }
            try {
                if (!ready()) wake.receive()
            } finally {
                elevatedJob.cancel()
                screenJob.cancel()
            }
        }
    } finally {
        unregister()
    }
}
