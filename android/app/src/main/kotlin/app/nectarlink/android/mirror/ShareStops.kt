// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.ScreenYes.Sight
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Counts the stops made on this phone, so one also ends what is only starting: a start reads
 * [count] before it looks whether the PC may, and doesn't go on once that has changed. A stop
 * takes the PC's yes back first ([ScreenYes.takeBack]), then counts here, then closes what's
 * open: a start then either still had the yes and sees the stop, or has to ask.
 */
internal object ShareStops {
    private val stops = HashMap<Pair<String?, Sight>, Int>()
    private val _made = MutableStateFlow(0)

    /** All stops so far, for what waits and has to hear of the next one at once. */
    val made: StateFlow<Int> = _made.asStateFlow()

    /** [sight] was stopped for [pcId], or for every PC. */
    @Synchronized
    fun stop(sight: Sight, pcId: String? = null) {
        val key = pcId to sight
        stops[key] = (stops[key] ?: 0) + 1
        _made.value += 1
    }

    /** Both sights at once: this phone ended the connection to [pcId], or to every PC. */
    fun stopAll(pcId: String? = null) = Sight.entries.forEach { stop(it, pcId) }

    @Synchronized
    fun count(pcId: String, sight: Sight): Int = (stops[pcId to sight] ?: 0) + (stops[null to sight] ?: 0)
}
