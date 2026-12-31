// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import app.nectarlink.android.ui.remote.ScreenControlsPrefs

/**
 * Where the pages are kept, on this phone only. Until someone changes one, nothing is saved and the
 * standard pages show, with the Screen buttons PCs had before ([OldScreenControls]).
 */
internal class PagesStore(private val context: Context) {
    private val prefs: SharedPreferences = prefs(context)

    /** The pages for [pcs], the paired PCs. */
    fun load(pcs: Set<String>): ControlPages {
        val saved = prefs.getString(PAGES, null) ?: return standard(pcs)
        PagesJson.read(saved)?.let { return it }
        // Damaged, or from a newer version that was here before: kept aside, never thrown away.
        prefs.edit { putString(ASIDE, saved).remove(PAGES) }
        return standard(pcs)
    }

    /** Whether someone changed a page. Until then Control PC opens on the Touchpad, as it always did. */
    val changed: Boolean get() = prefs.contains(PAGES)

    fun save(pages: ControlPages) {
        prefs.edit { putString(PAGES, PagesJson.write(pages)) }
    }

    /** What's saved once the pages in [text] are imported: the Screen buttons PCs have of their own stay. */
    fun imported(text: String): String {
        val pages = PagesJson.read(text) ?: return text
        val here = prefs.getString(PAGES, null)?.let(PagesJson::read) ?: standard(emptySet())
        return PagesJson.write(pages.copy(screens = here.screens))
    }

    /** The page [pc] was last on. */
    fun lastPage(pc: String): String? = prefs.getString("$LAST_PAGE$pc", null)

    fun setLastPage(pc: String, page: String) {
        prefs.edit { putString("$LAST_PAGE$pc", page) }
    }

    private fun standard(pcs: Set<String>): ControlPages =
        OldScreenControls.moved(PageKinds.standard(), ScreenControlsPrefs.all(context), pcs)

    companion object {
        const val PREFS = "control_pages"
        const val PAGES = "pages_v1"

        /** Pages this version couldn't read. */
        const val ASIDE = "pages_v1_aside"
        private const val LAST_PAGE = "last_page_"

        private fun prefs(context: Context): SharedPreferences =
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

        /** What was kept for the PC [pc], once it's unpaired. */
        fun forget(context: Context, pc: String) {
            val prefs = prefs(context)
            val pages = prefs.getString(PAGES, null)?.let(PagesJson::read)
            prefs.edit {
                remove("$LAST_PAGE$pc")
                if (pages != null && pc in pages.screens) putString(PAGES, PagesJson.write(pages.copy(screens = pages.screens - pc)))
            }
        }

        /** What's kept for the PC [old] is [new]'s, unless that one has its own. */
        fun move(context: Context, old: String, new: String) {
            val prefs = prefs(context)
            val last = prefs.getString("$LAST_PAGE$old", null)
            val pages = prefs.getString(PAGES, null)?.let(PagesJson::read)
            val screen = pages?.screens?.get(old)
            if (last == null && screen == null) return
            prefs.edit {
                remove("$LAST_PAGE$old")
                if (last != null && !prefs.contains("$LAST_PAGE$new")) putString("$LAST_PAGE$new", last)
                if (pages != null && screen != null) {
                    putString(PAGES, PagesJson.write(pages.copy(screens = mapOf(new to screen) + (pages.screens - old))))
                }
            }
        }

        /** The page that opens on [pc]: the one asked for, the last one there, or the first that shows. */
        fun opening(pages: ControlPages, changed: Boolean, last: String?): String {
            val standard = pages.shown.firstOrNull { it.kind == PageKind.TOUCHPAD } ?: pages.shown.first()
            if (!changed) return standard.id
            val wanted = when (val first = pages.first) {
                OpensFirst.LastUsed -> last
                is OpensFirst.Page -> first.id
            }
            return (pages.shown.firstOrNull { it.id == wanted } ?: pages.shown.first()).id
        }
    }
}
