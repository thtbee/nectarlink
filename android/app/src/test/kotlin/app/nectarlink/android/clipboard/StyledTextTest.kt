// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.app.Application
import android.graphics.Typeface
import android.text.SpannableString
import android.text.style.StyleSpan
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class StyledTextTest {

    private val bold = SpannableString("Hello").apply { setSpan(StyleSpan(Typeface.BOLD), 0, 5, 0) }

    @Test
    fun `styles are written as HTML`() {
        assertTrue(styledHtml(bold)!!.contains("<b>Hello</b>"))
    }

    @Test
    fun `plain text has no HTML`() {
        assertNull(styledHtml("Hello"))
        assertNull(styledHtml(SpannableString("Hello")))
        assertNull(styledHtml(null))
    }

    @Test
    fun `text Android can't write as HTML has none, instead of closing the app (#1661)`() {
        assertNull(styledHtml(bold) { throw NullPointerException() })
        assertNull(styledHtml(bold) { "  " })
        assertEquals("<p>x</p>", styledHtml(bold) { "<p>x</p>" })
    }
}
