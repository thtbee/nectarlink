// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Where presses go: the PC, over [HoldLine] too, and this phone. */
internal interface PressLine : HoldLine {
    /** Sends [order]; [done] hears whether the PC did it. */
    fun send(order: Order.ToPc, done: (Boolean) -> Unit = {})

    /** Presses a Deck button; one that restarts or shuts down asks first. */
    fun deck(tile: String, done: (Boolean) -> Unit = {})
    fun goTo(page: String)
    fun onPhone(what: PhoneAction)

    /** Says why nothing happened. */
    fun refused(why: Lack)
}

/** What holding a button does on the PC in use. */
internal enum class HoldWay {
    /** It stays down. */
    DOWN,

    /** It's pressed again and again. */
    REPEATS,

    /** It's pressed once. */
    ONCE,

    /** It waits for the next key. */
    WAITS,
}

/**
 * What buttons, gestures and volume buttons do when pressed: once, again while they're held, or down
 * until let go. One for each time a PC's page shows.
 */
internal class Presses(
    private val line: PressLine,
    private val scope: CoroutineScope,
    private val pc: () -> PcAbilities,
    /** Whether the PC is connected. While it isn't nothing goes down: it would once the PC is back, long after the press. */
    private val there: () -> Boolean = { true },
    private val pages: () -> ControlPages,
) {
    /** Ctrl and the like that wait for the next key. */
    var waiting by mutableStateOf(emptySet<Mod>())
        private set

    /** The buttons that are down now, for drawing them so. */
    var down by mutableStateOf(emptySet<String>())
        private set

    /** The button that went on while it was held, until the next one is pressed: lifting the finger isn't a tap then. */
    var repeated: String? = null
        private set

    private val held = HeldKeys(line, whole = { pc().holds }, scope)
    private var repeating: Pair<String, Job>? = null

    /** Does [act] once. */
    fun once(act: Act, fromPad: Boolean = false) {
        val order = orderFor(act, pc(), pages(), waiting, fromPad)
        if (usesWaiting(act, order)) waiting = emptySet()
        carryOut(order)
    }

    /** The finger goes down on [button], one that's held or that [repeatsWhileHeld]. */
    fun pressed(button: PageButton) {
        repeated = null
        when {
            button.press == Press.HELD -> hold(button)
            // The first time is a moment from now: a finger that lifts before is a tap, and does it once.
            repeatsWhileHeld(button) -> repeat(button, REPEAT_AFTER_MS, REPEAT_MS)
        }
    }

    /** The finger is gone. */
    fun released(button: PageButton) {
        stopRepeating(button.id)
        if (button.press == Press.HELD) letGoOf(button.id)
    }

    /** A tap, for what isn't done by [pressed] already. */
    fun tapped(button: PageButton) {
        when {
            button.press != Press.STAYS || heldFor(button.act, pc()) == null -> once(button.act)
            button.id in down -> letGoOf(button.id)
            holdWay(button, pc()) == HoldWay.DOWN -> holdDown(button)
            else -> once(button.act)
        }
    }

    /** Everything is let go: another page, editing, leaving, a lost link. */
    fun letGo() {
        repeating?.second?.cancel()
        repeating = null
        held.letGo()
        down = emptySet()
        waiting = emptySet()
    }

    /** Lets go of the buttons that aren't among [shown] any more: nobody could see what's down, or tap it again. */
    fun keepOnly(shown: Set<String>) = (down - shown).forEach(::letGoOf)

    fun use(mods: Set<Mod>) {
        waiting = mods
    }

    private fun hold(button: PageButton) {
        // One that can't stay down on this PC is pressed.
        if (heldFor(button.act, pc()) == null) return once(button.act)
        when (holdWay(button, pc())) {
            HoldWay.DOWN -> holdDown(button)
            HoldWay.REPEATS -> {
                once(button.act)
                repeat(button, HOLD_REPEAT_MS, HOLD_REPEAT_MS)
            }
            HoldWay.WAITS, HoldWay.ONCE -> once(button.act)
        }
    }

    private fun holdDown(button: PageButton) {
        val keys = heldFor(button.act, pc()) ?: return
        pc().lacks(button.act, pages())?.let { return line.refused(it) }
        if (!there()) return
        held.press(button.id, keys)
        down = down + button.id
    }

    private fun letGoOf(id: String) {
        held.release(id)
        down = down - id
    }

    private fun repeat(button: PageButton, after: Long, every: Long) {
        repeating?.second?.cancel()
        if (!there() || orderFor(button.act, pc(), pages(), waiting) is Order.Refused) return
        repeating = button.id to scope.launch {
            delay(after)
            while (true) {
                repeated = button.id
                once(button.act)
                delay(every)
            }
        }
    }

    private fun stopRepeating(id: String) {
        if (repeating?.first != id) return
        repeating?.second?.cancel()
        repeating = null
    }

    private fun carryOut(order: Order) {
        when (order) {
            is Order.DeckTile -> line.deck(order.tile)
            is Order.ToPc -> line.send(order)
            is Order.Waits -> waiting = if (order.mod in waiting) waiting - order.mod else waiting + order.mod
            is Order.GoTo -> line.goTo(order.page)
            is Order.OnPhone -> line.onPhone(order.what)
            is Order.Refused -> line.refused(order.why)
            is Order.InTurn -> scope.launch { inTurn(order.orders) }
        }
    }

    /** One after the other. A PC that doesn't answer for [STEP_MS] ends it, as one that says no does. */
    private suspend fun inTurn(orders: List<Order.ToPc>) {
        for (order in orders) {
            val answer = CompletableDeferred<Boolean>()
            if (order is Order.DeckTile) line.deck(order.tile, answer::complete) else line.send(order, answer::complete)
            if (withTimeoutOrNull(STEP_MS) { answer.await() } != true) return
        }
    }

    companion object {
        /** As a keyboard does: a moment, then quickly. */
        const val REPEAT_AFTER_MS = 400L
        const val REPEAT_MS = 90L

        /** "While held" on a PC where keys can't stay down. */
        const val HOLD_REPEAT_MS = 120L
        const val STEP_MS = 5_000L

        /** What holding [button] does on [pc]. */
        fun holdWay(button: PageButton, pc: PcAbilities): HoldWay {
            val does = Actions.of(button.act)?.does
            return when {
                pc.holds || does is Does.MouseButton -> HoldWay.DOWN
                does is Does.Waits -> HoldWay.WAITS
                button.press == Press.HELD -> HoldWay.REPEATS
                else -> HoldWay.ONCE
            }
        }

        /** Whether [button] goes on while it's held: arrows, Backspace, volume. */
        fun repeatsWhileHeld(button: PageButton): Boolean =
            button.press == Press.ONCE && Actions.of(button.act)?.repeats == true
    }
}
