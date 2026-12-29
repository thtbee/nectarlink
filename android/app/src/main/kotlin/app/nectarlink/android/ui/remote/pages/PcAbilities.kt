// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.core.DeckTile

/** Why a PC can't do something; [text] says so, with the PC's name where it has room for one. */
internal enum class Lack(@StringRes val text: Int) {
    /** The PC's NectarLink is from before it. */
    NEWER_PC(R.string.pages_lack_newer),
    NOT_ON_MAC(R.string.pages_lack_not_on_mac),
    /** The Deck button is on another PC. */
    OTHER_PC(R.string.pages_lack_other_pc),
    TILE_GONE(R.string.pages_lack_tile_gone),
    PAGE_GONE(R.string.pages_lack_page_gone),
    TURNED_OFF(R.string.pages_lack_turned_off),
    /** This phone's own app doesn't know it: the pages came from a newer one. */
    NEWER_PHONE(R.string.pages_lack_newer_phone),
}

/** What the PC in use can do of what the pages ask of it. */
internal data class PcAbilities(
    val id: String,
    val name: String,
    val mac: Boolean = false,
    val linux: Boolean = false,
    /** `input.hold`: keys that stay down, and the ones older PCs refuse. */
    val holds: Boolean = false,
    /** `input.gestures`. */
    val gestures: Boolean = false,
    /** Its Deck's buttons, or null while they aren't known. */
    val deck: Map<String, DeckTile>? = null,
) {
    /** Why the PC can't do [act], or null when it can. [fromPad]: a gesture rather than a button. */
    fun lacks(act: Act, pages: ControlPages, fromPad: Boolean = false): Lack? = when (act) {
        is Act.Named -> Actions.of(act.id)?.let { lacks(it, fromPad) } ?: Lack.NEWER_PHONE.takeIf { Actions.of(act.id) == null }
        is Act.Combo -> lacks(act.chord)
        is Act.Typed -> Lack.TURNED_OFF.takeIf { act.off }
        is Act.Steps -> if (act.off) Lack.TURNED_OFF else act.steps.firstNotNullOfOrNull { lacks(it, pages) }
        is Act.GoTo -> Lack.PAGE_GONE.takeIf { pages.page(act.page) == null }
        is Act.Deck -> when {
            act.pc != id -> Lack.OTHER_PC
            // Not known yet: it may be there.
            deck != null && act.tile !in deck -> Lack.TILE_GONE
            else -> null
        }
    }

    private fun lacks(action: Action, fromPad: Boolean): Lack? = when {
        !action.onMac && mac -> Lack.NOT_ON_MAC
        action.newer && !holds -> Lack.NEWER_PC
        // Play goes through the media controls elsewhere; a Mac has only the keys.
        action.does is Does.Media && mac && !holds -> Lack.NEWER_PC
        byGesture(action, fromPad) -> null
        action.does is Does.Keys -> lacks(chordOf(action.does))
        else -> null
    }

    private fun lacks(chord: Chord): Lack? = Lack.NEWER_PC.takeIf {
        // A sign alone is typed as text on an older PC; with Ctrl it's no key there. So are F1 and the like with nothing.
        !holds && (chord.key in Keys.newer || (chord.isSign && chord.mods.isNotEmpty()))
    }

    /** Whether the PC does [action] as a touchpad gesture. */
    fun byGesture(action: Action, fromPad: Boolean): Boolean =
        gestures && action.gesture != null && (fromPad || action.gestureFromButton || inItsOwnWay(action))

    /** Whether a button does [action] on this Linux PC with keys only its desktop knows. */
    fun inItsOwnWay(action: Action): Boolean = linux && gestures && holds && action.gestureOnLinux

    /** The keys that do it on this PC. */
    fun chordOf(does: Does.Keys): Chord = when {
        mac -> does.onMac
        // One from before `input.hold` doesn't take all of them.
        linux && holds -> does.onLinux
        else -> does.chord
    }

    /** Whether [chord] goes over as typed text, which some apps don't take for the key. */
    fun types(chord: Chord): Boolean = chord.isCharacterAlone && !holds

    companion object {
        const val HOLDS = "input.hold"
        const val GESTURES = "input.gestures"
        private const val MAC = "macos"
        private const val LINUX = "linux"

        fun of(device: Device): PcAbilities = PcAbilities(
            id = device.id,
            name = device.name,
            mac = device.os == MAC,
            linux = device.os == LINUX,
            holds = device.has(HOLDS),
            gestures = device.has(GESTURES),
            deck = device.deckLayout?.pages?.flatMap { it.tiles }?.associateBy { it.id },
        )
    }
}
