// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.IOException
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import kotlin.concurrent.thread

/**
 * [block]'s result, or an [IOException] when it takes longer than [ms]: for
 * calls that wait on another process or a socket with no time limit of their
 * own. It runs on its own thread, and [giveUp] then ends what it waits for.
 */
internal fun <T> within(ms: Long, giveUp: () -> Unit = {}, block: () -> T): T {
    val done = CompletableFuture<T>()
    thread(isDaemon = true, name = "elevated-within") {
        try {
            done.complete(block())
        } catch (e: Throwable) {
            done.completeExceptionally(e)
        }
    }
    try {
        return done.get(ms, TimeUnit.MILLISECONDS)
    } catch (_: TimeoutException) {
        thread(isDaemon = true, name = "elevated-give-up") { runCatching(giveUp) }
        throw IOException("no answer within $ms ms")
    } catch (e: ExecutionException) {
        throw e.cause ?: e
    }
}
