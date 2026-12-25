// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.ui.home.HomeHeaderAction.EDIT
import app.nectarlink.android.ui.home.HomeHeaderAction.GUIDE
import app.nectarlink.android.ui.home.HomeHeaderAction.PAIR
import app.nectarlink.android.ui.home.HomeHeaderAction.WHATS_NEW
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class HomeHeaderFitTest {
    // A 360 dp wide phone, less Home's 16 dp sides.
    private val phone = 328f

    @Test
    fun everythingStaysBesideAShortTitle() {
        // English: "Home" and "Guide".
        val fit = fitHomeHeader(phone, titleDp = 70f, guideDp = 61f, canEdit = true)
        assertEquals(setOf(GUIDE, EDIT, WHATS_NEW, PAIR), fit.inRow)
        assertTrue(fit.inMenu.isEmpty())
    }

    @Test
    fun aLongTitleIsNeverCutOnACommonPhone() {
        // #1173, Polish: "Ekran główny" beside "Przewodnik" and four icons was cut to "Ekran ...".
        val fit = fitHomeHeader(phone, titleDp = 165f, guideDp = 100f, canEdit = true)
        assertEquals(setOf(EDIT), fit.inRow)
        assertEquals(listOf(GUIDE, WHATS_NEW, PAIR), fit.inMenu)
        assertTrue(needed(165f, 100f, fit) <= phone)
        // A wider phone (411 dp) keeps more beside it.
        val wide = fitHomeHeader(379f, titleDp = 165f, guideDp = 100f, canEdit = true)
        assertEquals(setOf(EDIT, WHATS_NEW, PAIR), wide.inRow)
        assertEquals(listOf(GUIDE), wide.inMenu)
    }

    @Test
    fun actionsMoveInOrderGuideWhatsNewPairThenEdit() {
        val title = 100f
        val guide = 80f
        val moved = (400 downTo 100).map { width -> fitHomeHeader(width.toFloat(), title, guide, canEdit = true).inMenu.toSet() }
        val seen = moved.distinct()
        assertEquals(
            listOf(emptySet(), setOf(GUIDE), setOf(GUIDE, WHATS_NEW), setOf(GUIDE, WHATS_NEW, PAIR), setOf(GUIDE, WHATS_NEW, PAIR, EDIT)),
            seen,
        )
    }

    @Test
    fun theMenuKeepsTheRowsOrder() {
        val fit = fitHomeHeader(100f, titleDp = 90f, guideDp = 80f, canEdit = true)
        assertEquals(listOf(GUIDE, EDIT, WHATS_NEW, PAIR), fit.inMenu)
        assertTrue(fit.inRow.isEmpty())
    }

    @Test
    fun noEditWithoutADevice() {
        val roomy = fitHomeHeader(phone, titleDp = 70f, guideDp = 61f, canEdit = false)
        assertEquals(setOf(GUIDE, WHATS_NEW, PAIR), roomy.inRow)
        val tight = fitHomeHeader(100f, titleDp = 90f, guideDp = 80f, canEdit = false)
        assertEquals(listOf(GUIDE, WHATS_NEW, PAIR), tight.inMenu)
    }

    @Test
    fun whateverItPicksFitsWhenAnythingCan() {
        for (width in 150..500 step 7) {
            for (title in 40..260 step 11) {
                for (guide in listOf(58f, 75f, 110f)) {
                    val fit = fitHomeHeader(width.toFloat(), title.toFloat(), guide, canEdit = true)
                    // Refresh and More options alone are the least the row holds.
                    val least = title + 2 * HOME_HEADER_ICON_DP + 2 * HOME_HEADER_GAP_DP
                    if (least <= width) assertTrue("$width $title $guide", needed(title.toFloat(), guide, fit) <= width)
                    assertEquals(4, fit.inRow.size + fit.inMenu.size)
                }
            }
        }
    }

    /** The width the row takes with [fit], as the header lays it out. */
    private fun needed(title: Float, guide: Float, fit: HomeHeaderFit): Float {
        val buttons = fit.inRow.size + 1 + if (fit.inMenu.isEmpty()) 0 else 1
        val rowWidths = fit.inRow.sumOf { (if (it == GUIDE) guide else HOME_HEADER_ICON_DP).toDouble() }.toFloat()
        return title + rowWidths + (buttons - fit.inRow.size) * HOME_HEADER_ICON_DP + buttons * HOME_HEADER_GAP_DP
    }
}
