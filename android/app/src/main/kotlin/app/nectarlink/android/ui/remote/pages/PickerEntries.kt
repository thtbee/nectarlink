// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.content.res.Resources
import app.nectarlink.android.ui.remote.isNumberedDeckTileId
import app.nectarlink.android.ui.deck.deckTileIcon
import java.text.Normalizer

/** Something the picker offers. */
internal data class PickEntry(val act: Act, val title: String, val line: String, val icon: Int, val faint: Boolean)

/** What the picker offers for [into] on [page], and what a search finds. */
internal class PickerEntries(
    private val resources: Resources,
    private val names: ActNames,
    private val pc: PcAbilities,
    private val pages: ControlPages,
    private val page: ControlPage,
    private val into: PickInto,
    /** It's one of several steps: only what goes to the PC. */
    private val asStep: Boolean,
) {
    private val fromPad = into is PickInto.Gesture

    val common: List<PickEntry> = Actions.common.filter(::offered).map { entry(Act.Named(it.id)) }

    fun of(group: ActionGroup): List<PickEntry> {
        val own = Actions.all.filter { it.group == group && offered(it) }.map { entry(Act.Named(it.id)) }
        return if (group == ActionGroup.PHONE) own + otherPages() else own
    }

    /** The PC's Deck, without the tiles older PCs can't press from here. */
    val deck: List<PickEntry> = pc.deck?.values.orEmpty().filter(::worksOnPages).map { tile ->
        entry(Act.Deck(pc.id, tile.id)).copy(icon = deckTileIcon(tile))
    }

    /** The Deck has buttons that need a newer PC to be pressed from here. */
    val deckNeedsUpdate: Boolean = pc.deck?.values.orEmpty().any { isNumberedDeckTileId(it.id) }

    /** Everything whose name, keys or other words have each word of [query]. */
    fun search(query: String): List<PickEntry> {
        val words = plain(query).split(' ', '+').filter { it.isNotEmpty() }
        if (words.isEmpty()) return emptyList()
        val all = ActionGroup.entries.flatMap(::of) + deck
        return all.filter { entry -> words.all { it in searched(entry) } }
            // What's called that comes before what only has it somewhere.
            .sortedByDescending { plain(it.title).startsWith(words.first()) }
    }

    private fun searched(entry: PickEntry): String {
        val action = Actions.of(entry.act)
        val more = listOfNotNull(action?.words?.takeIf { it != 0 }, action?.short, action?.group?.title).map(resources::getString)
        return plain((listOf(entry.title, entry.line) + more).joinToString(" ").replace('+', ' '))
    }

    private fun offered(action: Action): Boolean = when {
        action.only != null && action.only != page.surface -> false
        asStep -> action.does !is Does.OnPhone && action.does !is Does.Waits
        action.id == Actions.NOTHING -> into is PickInto.Gesture
        else -> true
    }

    private fun otherPages(): List<PickEntry> =
        if (asStep) emptyList() else pages.pages.filter { it.id != page.id }.map { entry(Act.GoTo(it.id)).copy(icon = it.kind.icon) }

    private fun entry(act: Act) = PickEntry(
        act = act,
        title = names.title(act),
        line = names.line(act, fromPad),
        icon = Actions.of(act)?.icon ?: 0,
        faint = pc.lacks(act, pages, fromPad) != null,
    )

    companion object {
        /** [text] for comparing: small letters, no accents. */
        private fun plain(text: String): String =
            Normalizer.normalize(text.lowercase(), Normalizer.Form.NFD).filter { Character.getType(it) != Character.NON_SPACING_MARK.toInt() }
    }
}
