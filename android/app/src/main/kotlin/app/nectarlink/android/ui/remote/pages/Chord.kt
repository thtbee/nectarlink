// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

/** A key that changes others. A Mac holds Command for [CTRL], Option for [ALT] and Control for [WIN]. */
internal enum class Mod(val wire: String) {
    CTRL("ctrl"),
    WIN("win"),
    ALT("alt"),
    SHIFT("shift"),
    ;

    companion object {
        fun of(wire: String): Mod? = entries.firstOrNull { it.wire == wire }
    }
}

/** A key by its name on the wire, with the keys held during it: `ctrl+shift+t`. */
internal data class Chord(val key: String, val mods: Set<Mod> = emptySet()) {
    /** The modifiers as `remote.input` names them, always in one order. */
    val wireMods: List<String> get() = Mod.entries.filter { it in mods }.map { it.wire }

    /** A letter with nothing held: it's typed, unless the PC takes it as a key. */
    val isLetterAlone: Boolean get() = mods.isEmpty() && key.length == 1 && key[0] in 'a'..'z'

    /** A digit or a sign with nothing held. */
    val isCharacterAlone: Boolean get() = mods.isEmpty() && key.length == 1

    /** One of `- = [ ] ; ' , . /` and so on, which older PCs don't know as a key. */
    val isSign: Boolean get() = key.length == 1 && key[0] !in 'a'..'z' && key[0] !in '0'..'9'

    override fun toString(): String = (wireMods + key).joinToString("+")

    companion object {
        /** Reads `ctrl+shift+t`; null when a part isn't a key. */
        fun parse(text: String): Chord? {
            val parts = text.split('+')
            val key = parts.last()
            if (!Keys.isKey(key)) return null
            val mods = parts.dropLast(1).map { Mod.of(it) ?: return null }
            return Chord(key, mods.toSet())
        }

        /** A chord written in the code. */
        fun of(text: String): Chord = requireNotNull(parse(text)) { "not a chord: $text" }
    }
}

/** The keys a combination can use, as `docs/protocol/remote.md` names them. */
internal object Keys {
    /** Keys with a name, in the order the picker shows them. */
    val named: List<String> = listOf(
        "escape", "tab", "enter", "space", "backspace", "delete", "left", "up", "down", "right",
        "home", "end", "page_up", "page_down",
    ) + (1..12).map { "f$it" }

    /** Only on a PC that offers `input.hold`. */
    val newer: List<String> = listOf("insert", "print_screen")

    /** Signs a PC with `input.hold` takes as keys. */
    const val SIGNS = "-=[];',./\\`"

    fun isKey(key: String): Boolean = key in named || key in newer ||
        (key.length == 1 && (key[0] in 'a'..'z' || key[0] in '0'..'9' || key[0] in SIGNS))
}
