// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.PcBacklight
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/**
 * The screens each PC said it can set the brightness of. A PC tells only while something here
 * shows them, but its last list is kept until the PC goes: the sliders are then there at once
 * when the card scrolls back into view, and nothing below them moves.
 */
internal class PcBacklightLists {
    /** How many places show a PC's list: the card, and "Choose what it shows" over it. */
    private val showing = HashMap<String, Int>()

    private val _lists = MutableStateFlow<Map<String, List<PcBacklight>>>(emptyMap())

    val lists: StateFlow<Map<String, List<PcBacklight>>> = _lists.asStateFlow()

    /** One more place shows [pc]'s list. Whether it's the first, so the PC has to be asked. */
    fun open(pc: String): Boolean = synchronized(showing) {
        val places = (showing[pc] ?: 0) + 1
        showing[pc] = places
        places == 1
    }

    /** One place fewer shows it. Whether it was the last, so the PC can stop. */
    fun close(pc: String): Boolean = synchronized(showing) {
        val places = showing[pc] ?: return@synchronized false
        if (places > 1) showing[pc] = places - 1 else showing.remove(pc)
        places == 1
    }

    fun isOpen(pc: String): Boolean = synchronized(showing) { pc in showing }

    /** [pc] sent its [list]. One that comes after the last place closed is dropped. */
    fun came(pc: String, list: List<PcBacklight>) {
        if (isOpen(pc)) _lists.update { it + (pc to list) }
    }

    /** [pc] is away, not paired any more, or doesn't tell: its screens may be others by the next time. */
    fun forget(pc: String) = _lists.update { it - pc }

    /** The core stopped: every PC is away. */
    fun forgetAll() {
        _lists.value = emptyMap()
    }
}
