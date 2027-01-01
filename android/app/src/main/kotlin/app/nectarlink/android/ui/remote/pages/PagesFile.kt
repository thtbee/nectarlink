// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

/**
 * The pages in a settings file, for one's next phone. A PC's own Deck and Screen buttons stay behind:
 * a file names no device. A text or several steps from a file come turned off, whoever wrote it.
 */
internal object PagesFile {
    /** [pages] as a file holds them. */
    fun out(pages: ControlPages): ControlPages = pages.copy(pages = pages.pages.map(::withoutDeck), screens = emptyMap())

    /** [pages] from a file, as they're saved here. */
    fun into(pages: ControlPages): ControlPages {
        val own = out(pages)
        return PageRules.mended(own.copy(pages = own.pages.map { page -> page.eachAct { it.turned(off = true) } }))
    }

    /** The texts and steps that [into] turned off, to name them. */
    fun turnedOff(pages: ControlPages): List<PageButton> = pages.pages.flatMap { page ->
        val others = (page.gestures.values + listOfNotNull(page.volume.up, page.volume.down)).map { PageButton("", it) }
        page.buttons + others
    }.filter { it.act.isOff }

    private fun withoutDeck(page: ControlPage): ControlPage {
        fun row(row: ButtonRow) = row.copy(buttons = row.buttons.filter { !hasDeck(it.act) })
        return page.copy(
            rows = page.rows.map(::row).filter { it.buttons.isNotEmpty() },
            gestures = page.gestures.filterValues { !hasDeck(it) },
            volume = VolumeActs(page.volume.up?.takeIf { !hasDeck(it) }, page.volume.down?.takeIf { !hasDeck(it) }),
            screen = page.screen?.let { it.copy(bar = row(it.bar), left = row(it.left), right = row(it.right)) },
        )
    }

    private fun hasDeck(act: Act): Boolean = act is Act.Deck || (act is Act.Steps && act.steps.any(::hasDeck))

    private fun ControlPage.eachAct(change: (Act) -> Act): ControlPage {
        fun row(row: ButtonRow) = row.copy(buttons = row.buttons.map { it.copy(act = change(it.act)) })
        return copy(
            rows = rows.map(::row),
            gestures = gestures.mapValues { change(it.value) },
            volume = VolumeActs(volume.up?.let(change), volume.down?.let(change)),
            screen = screen?.let { it.copy(bar = row(it.bar), left = row(it.left), right = row(it.right)) },
        )
    }
}
