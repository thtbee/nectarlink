// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.app.Application
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** The formatted version of a shared text only goes along when it reads as the text shown. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class SharedHtmlTest {

    private fun reads(html: String, text: String) = SendActivity.readsAs(html, text)

    @Test
    fun `formatting alone makes no difference`() {
        assertTrue(reads("<p>See you at <b>seven</b></p>", "See you at seven"))
        assertTrue(reads("<p>First</p><p>Second &amp; third</p>", "First\nSecond & third"))
        assertTrue(reads("<a href=\"https://example.com\">The page</a>&nbsp;I meant", "The page I meant"))
        assertTrue(reads("Milk:<ul><li>one</li><li>two</li></ul>", "Milk:\n• one\n• two"))
        assertTrue(reads("Milk:<ul><li>one</li><li>two</li></ul>", "Milk:\n* one\n- two"))
    }

    @Test
    fun `other words, more words or a picture do`() {
        assertFalse(reads("<p>Pay account 222</p>", "Pay account 111"))
        assertFalse(reads("Hello<span style=\"display:none\"> and more</span>", "Hello"))
        assertFalse(reads("Hello<img src=\"https://example.com/seen.png\">", "Hello"))
        assertFalse(reads("<p></p>", "Hello"))
    }

    @Test(timeout = 10_000)
    fun `a text full of empty lines or spaces doesn't hold up the question`() {
        assertTrue(reads("<p>Hello world</p>", "Hello" + "\n".repeat(150_000) + "world"))
        assertTrue(reads("<p>Hello world</p>", "Hello\n" + " ".repeat(150_000) + "world"))
    }

    @Test
    fun `more than can be compared in time is left out`() {
        val long = "a".repeat(SendActivity.COMPARED_CHARS + 1)
        assertFalse(reads("<p>$long</p>", long))
    }
}
