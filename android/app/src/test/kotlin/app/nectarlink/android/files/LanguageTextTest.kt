// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

import android.app.Application
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import java.text.Bidi

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "fa-rIR-ldrtl")
@ConscryptMode(ConscryptMode.Mode.OFF)
class LanguageTextTest {
    private val context = RuntimeEnvironment.getApplication()

    /** Whether the PC's name and the size after it are written as one run, as if they were one name. */
    private fun sizeSticksToName(name: String): Boolean {
        val line = "در حال ارسال به $name · ۳٫۴ مگابایت"
        val bidi = Bidi(line, Bidi.DIRECTION_RIGHT_TO_LEFT)
        val nameAt = bidi.getLevelAt(line.indexOf("BEE"))
        return (line.indexOf("BEE")..line.indexOf('۳')).all { bidi.getLevelAt(it) == nameAt }
    }

    @Test
    fun `a pc's name doesn't take the size beside it along`() {
        assertTrue("without it, it does", sizeSticksToName("BEE-PC"))
        assertTrue(!sizeSticksToName(context.setApart("BEE-PC")))
        assertEquals("", context.setApart(""))
    }

    @Test
    fun `a pairing code is in Persian's digits`() {
        assertEquals("۴۸۲۹۱۵", context.ownDigits("482915"))
    }

    @Test
    @Config(qualifiers = "ar-rEG-ldrtl")
    fun `Arabic has its names set apart and keeps its digits`() {
        assertNotEquals("BEE-PC", context.setApart("BEE-PC"))
        assertEquals("482915", context.ownDigits("482915"))
    }

    @Test
    @Config(qualifiers = "en-rUS-ldltr")
    fun `other languages stay as they are`() {
        assertEquals("BEE-PC", context.setApart("BEE-PC"))
        assertEquals("482915", context.ownDigits("482915"))
    }
}
