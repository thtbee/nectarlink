// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What stays down on the PC while something is held: keys and mouse buttons by their wire names. */
internal data class Held(val keys: List<String> = emptyList(), val buttons: List<String> = emptyList())

/** Where [HeldKeys] says what's down. */
internal interface HoldLine {
    /** Everything that's down now (`input.hold`). */
    fun hold(held: Held)

    /** One mouse button, for a PC without `input.hold`. */
    fun mouseButton(button: String, down: Boolean)
}

/**
 * The only way anything stays down on the PC. Like the gamepad, it says everything that's down, on
 * every change and again every [AGAIN_MS] while anything is: the PC lets go of it all after a second
 * of silence, so nothing hangs when this phone goes away. [letGo] is for another page, editing, leaving
 * and a lost link. A PC without `input.hold` ([whole] false) holds mouse buttons only.
 */
internal class HeldKeys(private val line: HoldLine, private val whole: () -> Boolean, private val scope: CoroutineScope) {
    private val down = LinkedHashMap<String, Held>()
    private var again: Job? = null

    val any: Boolean get() = down.isNotEmpty()

    fun isDown(id: String): Boolean = id in down

    /** The button [id] goes down with [held]. */
    fun press(id: String, held: Held) {
        if (id in down) return
        if (!whole()) {
            val before = state()
            down[id] = held.copy(keys = emptyList())
            (state().buttons - before.buttons.toSet()).forEach { line.mouseButton(it, down = true) }
            return
        }
        down[id] = held
        say()
    }

    fun release(id: String) {
        if (id !in down) return
        val before = state()
        down.remove(id)
        after(before)
    }

    /** Lets go of everything. */
    fun letGo() {
        if (down.isEmpty()) return
        val before = state()
        down.clear()
        after(before)
    }

    private fun after(before: Held) {
        // `again` runs only with a PC that takes the whole state, also when it changed since.
        if (again == null) (before.buttons - state().buttons.toSet()).forEach { line.mouseButton(it, down = false) } else say()
    }

    private fun say() {
        line.hold(state())
        if (down.isEmpty()) {
            again?.cancel()
            again = null
        } else if (again == null) {
            again = scope.launch {
                while (true) {
                    delay(AGAIN_MS)
                    line.hold(state())
                }
            }
        }
    }

    /** Everything that's down, each once and no more than the PC takes; the first pressed stay. */
    private fun state() = Held(
        keys = down.values.flatMap { it.keys }.distinct().take(MOST_KEYS),
        buttons = down.values.flatMap { it.buttons }.distinct().take(MOST_BUTTONS),
    )

    companion object {
        const val AGAIN_MS = 100L
        const val MOST_KEYS = 8
        const val MOST_BUTTONS = 3
    }
}

/** What stays down for [act] on [pc], or null when it can't be held. */
internal fun heldFor(act: Act, pc: PcAbilities): Held? {
    fun keys(chord: Chord) = Held(keys = chord.wireMods + chord.key)
    if (act is Act.Combo) return keys(act.chord)
    val action = Actions.of(act)
    // Only the PC knows its keys.
    if (action != null && pc.inItsOwnWay(action)) return null
    return when (val does = action?.does) {
        is Does.Keys -> keys(pc.chordOf(does))
        is Does.Shortcut -> if (does.name == "lock") null else keys(if (pc.mac) does.shownOnMac else does.shown)
        is Does.MouseButton -> Held(buttons = listOf(does.button))
        is Does.Waits -> Held(keys = listOf(does.mod.wire))
        else -> null
    }
}
