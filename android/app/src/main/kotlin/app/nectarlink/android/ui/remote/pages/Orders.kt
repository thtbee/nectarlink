// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

/** What pressing something comes to, for the PC in use. */
internal sealed interface Order {
    /** Goes to the PC. */
    sealed interface ToPc : Order

    /** A named key or shortcut, or a letter or digit with [mods]. */
    data class Key(val key: String, val mods: List<String> = emptyList()) : ToPc
    data class Text(val text: String) : ToPc {
        override fun toString(): String = "Text(${text.length} characters)"
    }
    data class Click(val button: String) : ToPc
    data class Wheel(val notches: Float) : ToPc
    data class Slide(val action: String) : ToPc
    data class Gesture(val name: String) : ToPc
    data class Volume(val step: Int) : ToPc

    /** Play, next or previous, by the PC's media controls. */
    data class Media(val key: String) : ToPc
    data class DeckTile(val tile: String) : ToPc

    /** Each once the PC has done the one before; the first that fails ends it. */
    data class InTurn(val orders: List<ToPc>) : Order
    data class Waits(val mod: Mod) : Order
    data class GoTo(val page: String) : Order
    data class OnPhone(val what: PhoneAction) : Order

    /** Nothing is sent: the PC can't do it. */
    data class Refused(val why: Lack) : Order
}

/**
 * What [act] comes to on [pc], with [waiting] the modifiers tapped before it. [fromPad]: a gesture,
 * which a PC that knows them does as its own touchpad would.
 */
internal fun orderFor(
    act: Act,
    pc: PcAbilities,
    pages: ControlPages,
    waiting: Set<Mod> = emptySet(),
    fromPad: Boolean = false,
): Order {
    pc.lacks(act, pages, fromPad)?.let { return Order.Refused(it) }
    return when (act) {
        is Act.Combo -> keyOrder(act.chord, pc, waiting)
        is Act.Typed -> Order.Text(act.text)
        is Act.GoTo -> Order.GoTo(act.page)
        is Act.Deck -> Order.DeckTile(act.tile)
        // Only what goes to the PC can be a step.
        is Act.Steps -> Order.InTurn(act.steps.mapNotNull { orderFor(it, pc, pages) as? Order.ToPc })
        is Act.Named -> {
            val action = Actions.of(act.id) ?: return Order.Refused(Lack.NEWER_PHONE)
            if (pc.byGesture(action, fromPad)) return Order.Gesture(checkNotNull(action.gesture))
            when (val does = action.does) {
                is Does.Keys -> keyOrder(pc.chordOf(does), pc, waiting)
                // The PC takes these without modifiers, so what waits goes on waiting.
                is Does.Shortcut -> Order.Key(does.name)
                is Does.MouseButton -> Order.Click(does.button)
                is Does.Wheel -> Order.Wheel(does.notches)
                is Does.Slide -> Order.Slide(does.action)
                is Does.Volume -> Order.Volume(does.step)
                is Does.Media -> if (pc.holds) Order.Key(does.key) else Order.Media(does.key)
                is Does.Waits -> Order.Waits(does.mod)
                is Does.OnPhone -> Order.OnPhone(does.what)
            }
        }
    }
}

private fun keyOrder(chord: Chord, pc: PcAbilities, waiting: Set<Mod>): Order {
    val whole = chord.copy(mods = chord.mods + waiting)
    if (pc.types(whole)) return Order.Text(whole.key)
    // A sign with Ctrl tapped before it.
    if (whole.isSign && !pc.holds) return Order.Refused(Lack.NEWER_PC)
    return Order.Key(whole.key, whole.wireMods)
}

/** Whether [act], done as [order], uses up the modifiers that wait. */
internal fun usesWaiting(act: Act, order: Order): Boolean =
    (order is Order.Key || order is Order.Text) && (act is Act.Combo || Actions.of(act)?.does is Does.Keys)
