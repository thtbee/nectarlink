// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.content.res.Resources
import app.nectarlink.android.R
import app.nectarlink.android.ui.deck.deckTileIcon
import app.nectarlink.core.DeckTile

/** How a page's buttons show, from what they do, what the PC can do and what's on. */
internal class ButtonFaces(
    private val resources: Resources,
    private val names: ActNames,
    private val pc: PcAbilities,
    private val pages: ControlPages,
    /** Any action's own icon while it shows something else, or its state: the keyboard open, dictating. */
    private val isOn: (PhoneAction) -> Boolean? = { null },
) {
    /** A page as it came says Ctrl and Win on a Mac too, as it did. */
    private val asBefore = ActNames(resources, pc.copy(mac = false), pages)

    /** [button] with what's [down] and the modifiers that wait. [asItCame]: see [ButtonFace.asItCame]. */
    fun of(button: PageButton, down: Set<String>, waiting: Set<Mod>, asItCame: Boolean): ButtonFace {
        val action = Actions.of(button.act)
        val lack = pc.lacks(button.act, pages)
        val does = action?.does
        val own = button.name != null
        val tile = tileOf(button.act)
        return ButtonFace(
            label = (if (asItCame) asBefore else names).onButton(button),
            description = description(button, lack, if (asItCame) asBefore else names),
            look = action?.look ?: ButtonLook.KEY,
            icon = if (tile != null) deckTileIcon(tile) else action?.icon ?: 0,
            iconOnly = action?.iconOnly == true && !own,
            on = when {
                button.press == Press.STAYS || button.press == Press.HELD -> button.id in down || does.isWaiting(waiting)
                does is Does.Waits -> does.mod in waiting
                does is Does.OnPhone -> isOn(does.what)
                else -> null
            },
            faint = lack != null,
            waits = does is Does.Waits,
            asItCame = asItCame,
        )
    }

    private fun Does?.isWaiting(waiting: Set<Mod>): Boolean = this is Does.Waits && mod in waiting

    private fun tileOf(act: Act): DeckTile? = (act as? Act.Deck)?.takeIf { it.pc == pc.id }?.let { pc.deck?.get(it.tile) }

    /** The name, how it's pressed when that isn't plain, and why the PC can't. */
    private fun description(button: PageButton, lack: Lack?, names: ActNames): String = listOfNotNull(
        names.whole(button),
        when (button.press) {
            Press.ONCE -> null
            Press.HELD -> resources.getString(R.string.pages_press_held)
            Press.STAYS -> resources.getString(R.string.pages_press_stays)
        },
        lack?.let(names::why),
    ).joinToString(". ")
}
