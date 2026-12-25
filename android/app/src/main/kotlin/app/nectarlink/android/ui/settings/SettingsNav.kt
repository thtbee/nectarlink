// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue

/** A row to light up once its page shows: [nonce] lets the same row light up twice in a row. */
internal data class SettingsHighlight(val page: SettingsPage, val row: String, val nonce: Int)

/**
 * Settings' own back stack, inside the Settings tab: home at the bottom, a section or a
 * device above it, a page of its own above that. Search pushes on top and lands by
 * replacing the stack with the one that shows the row.
 */
@Stable
internal class SettingsNav(initial: List<SettingsPage>) {
    val stack = mutableStateListOf<SettingsPage>().apply { addAll(initial.ifEmpty { listOf(SettingsPage.Home) }) }

    /** Whether the last move went deeper (pages slide in) or back (they slide out). */
    var forward by mutableStateOf(true)
        private set

    var highlight by mutableStateOf<SettingsHighlight?>(null)
        private set

    private var nonce by mutableIntStateOf(0)

    val top: SettingsPage get() = stack.last()

    val atHome: Boolean get() = stack.size == 1

    fun handlesBack(twoPane: Boolean): Boolean = !atHome && (!twoPane || stack.size > 2 || top == SettingsPage.Search)

    /** The page Back shows, or null where Back isn't Settings' to handle ([handlesBack]). */
    fun below(twoPane: Boolean): SettingsPage? = if (handlesBack(twoPane)) stack[stack.lastIndex - 1] else null

    fun reselect(twoPane: Boolean) {
        when {
            twoPane && top != SettingsPage.Search -> showBeside(SettingsPage.Search)
            atHome -> push(SettingsPage.Search)
            else -> home()
        }
    }

    fun push(page: SettingsPage) {
        if (top == page) return
        forward = true
        stack.add(page)
    }

    /** Back one page; false at home, where Back leaves Settings. */
    fun pop(): Boolean {
        if (stack.size <= 1) return false
        forward = false
        stack.removeAt(stack.lastIndex)
        return true
    }

    fun home() {
        if (atHome) return
        forward = false
        stack.removeRange(1, stack.size)
    }

    /** Opens [link]'s page with its parents under it, and lights up its row. */
    fun open(link: SettingsLink) {
        forward = true
        val pages = stackFor(link.page)
        stack.clear()
        stack.addAll(pages)
        highlight = link.row?.let { SettingsHighlight(link.page, it, ++nonce) }
    }

    /** On a tablet the list stays on the left: a pick there replaces what's on the right. */
    fun showBeside(page: SettingsPage) {
        if (stack.size == 2 && top == page) return
        forward = true
        stack.clear()
        stack.add(SettingsPage.Home)
        stack.add(page)
    }

    fun highlightShown(shown: SettingsHighlight) {
        if (highlight == shown) highlight = null
    }

    companion object {
        val saver: Saver<SettingsNav, List<String>> = Saver(
            save = { nav -> nav.stack.map { it.token } },
            restore = { tokens -> SettingsNav(tokens.mapNotNull(SettingsPage::parse)) },
        )
    }
}

@Composable
internal fun rememberSettingsNav(): SettingsNav =
    rememberSaveable(saver = SettingsNav.saver) { SettingsNav(listOf(SettingsPage.Home)) }
