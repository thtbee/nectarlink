// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.theme

import android.app.Application
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.text.TextRunShaper
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.font.createFontFamilyResolver
import androidx.compose.ui.unit.sp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode
import java.util.Locale

/** Which font each letter comes from with the app in Arabic or Persian, and in any other language. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class ArabicFontTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()

    private fun size(file: String) = app.assets.open("fonts/$file").use { it.readBytes().size }

    private fun paint(family: FontFamily, weight: Int) = Paint().apply {
        textSize = 100f
        typeface = createFontFamilyResolver(app).resolve(family, FontWeight(weight)).value as Typeface
    }

    /** The size of the font file [letter] is drawn from. */
    private fun fileOf(letter: String, paint: Paint): Int =
        TextRunShaper.shapeTextRun(letter, 0, letter.length, 0, letter.length, 0f, 0f, false, paint).getFont(0).buffer.capacity()

    @Test
    fun `arabic letters and digits come from Vazirmatn, the rest from the app's font`() {
        val fonts = AppFonts(app.assets, arabic = true)
        val vazirmatn = size("VazirmatnNL.ttf")
        for ((family, own) in listOf(fonts.sans to size("Figtree.ttf"), fonts.serif to size("InstrumentSerif-Regular.ttf"))) {
            val paint = paint(family, 400)
            for (letter in listOf("ب", "پ", "گ", "ی", "٤", "۴", "؟")) assertEquals(letter, vazirmatn, fileOf(letter, paint))
            for (letter in listOf("N", "4", "%")) assertEquals(letter, own, fileOf(letter, paint))
        }
    }

    @Test
    fun `bold is bold in both, and lines stay as tall`() {
        val sans = AppFonts(app.assets, arabic = true).sans
        for (text in listOf("پیام‌ها", "NectarLink")) {
            assertTrue(text, paint(sans, 700).measureText(text) != paint(sans, 400).measureText(text))
        }
        val plain = paint(AppFonts(app.assets).sans, 400).fontMetrics
        val both = paint(sans, 400).fontMetrics
        assertEquals(plain.ascent, both.ascent, 0.5f)
        assertEquals(plain.descent, both.descent, 0.5f)
        val bounds = Paint.FontMetricsInt().also { paint(sans, 400).getFontMetricsInt("پیام", 0, 4, 0, 4, true, it) }
        assertEquals(plain.ascent, bounds.ascent.toFloat(), 1f)
        assertEquals(plain.descent, bounds.descent.toFloat(), 1f)
    }

    @Test
    fun `other languages keep the system's arabic letters`() {
        val paint = paint(AppFonts(app.assets).sans, 400)
        assertNotEquals(size("VazirmatnNL.ttf"), fileOf("ب", paint))
        assertEquals(size("Figtree.ttf"), fileOf("N", paint))
    }

    /** How wide [text] is on the screen, in the app's theme and the language the phone is in. */
    private fun shown(text: String): Float {
        var width = 0f
        compose.setContent {
            NectarlinkTheme(Appearance(theme = "bloom", mode = "light", dynamicColor = false)) {
                Text(text, style = MaterialTheme.typography.bodyLarge.copy(fontSize = 100.sp), softWrap = false, onTextLayout = {
                    width = it.multiParagraph.maxIntrinsicWidth
                })
            }
        }
        compose.waitForIdle()
        return width
    }

    private fun measured(arabic: Boolean, text: String): Float {
        val paint = paint(AppFonts(app.assets, arabic).sans, 400)
        paint.textSize = 100f * app.resources.displayMetrics.density
        return paint.measureText(text)
    }

    @Test
    @Config(qualifiers = "fa-ldrtl")
    fun `the app itself shows Persian in Vazirmatn`() {
        val text = "پیام‌ها"
        assertNotEquals("the two fonts differ in width", measured(false, text), measured(true, text), 2f)
        assertEquals(measured(true, text), shown(text), 2f)
    }

    @Test
    @Config(qualifiers = "fa-ldrtl")
    fun `a Persian phone's own font doesn't come first`() {
        val paint = paint(AppFonts(app.assets, arabic = true).sans, 400).apply { textLocale = Locale.forLanguageTag("fa") }
        assertEquals(size("VazirmatnNL.ttf"), fileOf("ب", paint))
    }
}
