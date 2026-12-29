// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.content.res.Resources
import app.nectarlink.android.R
import app.nectarlink.android.ui.deck.defaultDeckLabel

/** What things are called on screen: in the app's language, and a Mac's keys by the Mac's names. */
internal class ActNames(private val resources: Resources, private val pc: PcAbilities, private val pages: ControlPages) {
    fun page(page: ControlPage): String = page.name ?: resources.getString(page.kind.title)

    /** The whole name of [act], in lists and for TalkBack. */
    fun title(act: Act): String = when (act) {
        is Act.Named -> Actions.of(act.id)?.let { resources.getString(if (pc.mac) it.titleOnMac else it.title) }
            ?: resources.getString(R.string.pages_unknown)
        is Act.Combo -> keys(act.chord)
        is Act.Typed -> resources.getString(R.string.pages_text_quoted, clipped(act.text))
        is Act.Steps -> resources.getQuantityString(R.plurals.pages_steps, act.steps.size, act.steps.size)
        is Act.GoTo -> pages.page(act.page)?.let { resources.getString(R.string.pages_go_to, page(it)) }
            ?: resources.getString(R.string.pages_lack_page_gone)
        is Act.Deck -> deckLabel(act) ?: resources.getString(R.string.action_deck_pc)
    }

    /** What stands on [button]: its own name, or what fits. */
    fun onButton(button: PageButton): String = button.name ?: when (val act = button.act) {
        is Act.Named -> Actions.of(act.id)?.let { resources.getString(if (pc.mac) it.shortOnMac else it.short) } ?: title(act)
        is Act.Typed -> clipped(act.text)
        is Act.GoTo -> pages.page(act.page)?.let(::page) ?: title(act)
        else -> title(act)
    }

    /** The name somebody gave [button], or the whole one of what it does. */
    fun whole(button: PageButton): String = button.name ?: title(button.act)

    /** Under [title]: the keys it presses, or what kind of thing it is; why not, when the PC can't. */
    fun line(act: Act, fromPad: Boolean = false): String {
        pc.lacks(act, pages, fromPad)?.let { return why(it) }
        return when (act) {
            is Act.Combo -> if (pc.types(act.chord)) resources.getString(R.string.pages_line_typed) else ""
            is Act.Typed -> resources.getString(R.string.pages_line_text)
            is Act.Steps -> act.steps.joinToString(", ") { title(it) }
            is Act.GoTo -> resources.getString(R.string.pages_group_phone)
            is Act.Deck -> resources.getString(R.string.pages_line_deck, pc.name)
            is Act.Named -> Actions.of(act.id)?.let { line(it, title(act)) }.orEmpty()
        }
    }

    /** All that [act] does, with its texts in full, for a question about it. */
    fun inFull(act: Act): String = when (act) {
        is Act.Typed -> resources.getString(R.string.pages_text_quoted, act.text)
        is Act.Steps -> act.steps.withIndex().joinToString("\n") { (index, step) -> "${index + 1}. ${inFull(step)}" }
        else -> title(act)
    }

    fun why(lack: Lack): String = resources.getString(lack.text, pc.name)

    private fun line(action: Action, title: String): String = when (val does = action.does.takeIf { keysAreKnown(action) }) {
        // A key says its own name already.
        is Does.Keys -> keys(pc.chordOf(does)).takeIf { it != title && it != resources.getString(action.short) }.orEmpty()
        is Does.Shortcut -> keys(if (pc.mac) does.shownOnMac else does.shown)
        is Does.Waits -> resources.getString(R.string.pages_line_waits)
        else -> resources.getString(action.group.title)
    }

    /** Not what a Linux PC does in its desktop's own way ([Action.gestureOnLinux]): which keys that is, only it knows. */
    private fun keysAreKnown(action: Action): Boolean = !(pc.linux && action.gestureOnLinux && pc.byGesture(action, fromPad = false))

    /** `Ctrl+Shift+T`, or `Command+Shift+T`. */
    fun keys(chord: Chord): String = (Mod.entries.filter { it in chord.mods }.map(::mod) + key(chord.key)).joinToString("+")

    fun mod(mod: Mod): String {
        val action = checkNotNull(Actions.of(mod.wire))
        return resources.getString(if (pc.mac) action.titleOnMac else action.short)
    }

    /** What's printed on the key [key]. */
    fun key(key: String): String {
        val action = Actions.of(key)
        return when {
            action != null && !action.iconOnly -> resources.getString(action.short)
            action != null -> resources.getString(action.title)
            else -> key.uppercase()
        }
    }

    private fun deckLabel(act: Act.Deck): String? {
        val tile = pc.deck?.get(act.tile)?.takeIf { act.pc == pc.id } ?: return null
        return defaultDeckLabel(tile.label)?.let(resources::getString) ?: tile.label
    }

    private fun clipped(text: String): String = if (text.length <= CLIP) text else text.take(CLIP).trimEnd() + "…"

    private companion object {
        /** Letters of a text on a button or in a list. */
        const val CLIP = 24
    }
}
