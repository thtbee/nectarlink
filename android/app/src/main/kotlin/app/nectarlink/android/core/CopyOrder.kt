// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import java.util.concurrent.atomic.AtomicLong

/**
 * The order things were copied in on this phone. Sending goes PC by PC and a picture takes
 * a while to read, so an older copy can still have PCs left when a newer one goes out: those
 * get only the newer one. To a PC an older picture is on its way to, the core ends it.
 */
internal class CopyOrder {
    private val taken = AtomicLong()
    private val newest = AtomicLong()

    /** The place of something copied now. */
    fun next(): Long = taken.incrementAndGet()

    /** [copy] goes out. Not before that's certain: one that isn't sent replaces nothing. */
    fun goes(copy: Long) {
        newest.accumulateAndGet(copy, ::maxOf)
    }

    /** Whether something copied after [copy] goes out. */
    fun isReplaced(copy: Long): Boolean = newest.get() > copy
}
