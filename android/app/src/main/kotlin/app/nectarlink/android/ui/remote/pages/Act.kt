// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

/**
 * What a button, a gesture or a volume button does. Saved by meaning, not by key, so Close window is
 * Alt+F4 on Windows and Command+W on a Mac.
 */
internal sealed interface Act {
    /** One of the app's own [Actions], by its saved name. A name this version doesn't know is kept. */
    data class Named(val id: String) : Act

    /** A combination somebody put together. */
    data class Combo(val chord: Chord) : Act

    /** Types [text]. [off] while it came from a settings file and nobody turned it on yet. */
    data class Typed(val text: String, val off: Boolean = false) : Act {
        // What people write stays out of logs and reports, also by accident.
        override fun toString(): String = "Typed(${text.length} characters)"
    }

    /** One after the other, each once the PC has done the one before. */
    data class Steps(val steps: List<Act>, val off: Boolean = false) : Act {
        override fun toString(): String = "Steps(${steps.size})"
    }

    /** Opens another of the pages. */
    data class GoTo(val page: String) : Act

    /** Presses a button of the Deck of the PC [pc]. */
    data class Deck(val pc: String, val tile: String) : Act
}

/** Whether it waits to be turned on by hand ([Act.Typed], [Act.Steps]). */
internal val Act.isOff: Boolean
    get() = when (this) {
        is Act.Typed -> off
        is Act.Steps -> off
        else -> false
    }

/** The same, turned on or [off], where it can be. */
internal fun Act.turned(off: Boolean): Act = when (this) {
    is Act.Typed -> copy(off = off)
    is Act.Steps -> copy(off = off)
    else -> this
}

/** What the limits of a text and of several steps are. */
internal object ActLimits {
    /** Characters of a text. */
    const val TEXT = 250
    const val STEPS = 8
}
