// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.desk

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import java.util.Date
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/**
 * RTL layout tests for the Desk clock screen (#1600): clock digits, wide time row
 * (AM/PM and seconds), BiDi marks in time patterns, and media transport buttons.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class DeskRtlTest {
    @get:Rule
    val compose = createComposeRule()

    private fun assertLeftToRight(labels: List<String>) {
        val xs = labels.map { compose.onNodeWithText(it).fetchSemanticsNode().boundsInRoot.left }
        for (i in 0 until xs.lastIndex) {
            assertTrue(
                "Expected '${labels[i]}' (x=${xs[i]}) left of '${labels[i + 1]}' (x=${xs[i + 1]})",
                xs[i] < xs[i + 1],
            )
        }
    }

    @Test
    fun asciiDigitsStayLeftToRightInRtl() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                Digits("12:34", TextStyle.Default, reduced = true)
            }
        }
        assertLeftToRight(listOf("1", "2", ":", "3", "4"))
    }

    @Test
    fun arabicIndicDigitsStayLeftToRightInRtl() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                Digits("١٢:٣٤", TextStyle.Default, reduced = true)
            }
        }
        assertLeftToRight(listOf("١", "٢", ":", "٣", "٤"))
    }

    @Test
    fun persianDigitsStayLeftToRightInRtl() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                Digits("۱۲:۳۴", TextStyle.Default, reduced = true)
            }
        }
        assertLeftToRight(listOf("۱", "۲", ":", "۳", "۴"))
    }

    @Test
    fun digitsStayLeftToRightInLtr() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                Digits("12:34", TextStyle.Default, reduced = true)
            }
        }
        assertLeftToRight(listOf("1", "2", ":", "3", "4"))
    }

    @Test
    fun stackedHourAndMinuteRowsStayLeftToRightInRtl() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                Column {
                    Digits("12", TextStyle.Default, reduced = true)
                    Digits("34", TextStyle.Default, reduced = true)
                }
            }
        }
        assertLeftToRight(listOf("1", "2"))
        assertLeftToRight(listOf("3", "4"))
    }

    @Test
    fun wideTime24hPlacesSecondsRightOfMinutesInRtl() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                DeskWideTime(
                    time = "23:45",
                    amPm = "",
                    amPmFirst = false,
                    seconds = "09",
                    digitsStyle = TextStyle.Default,
                    smallStyle = TextStyle.Default,
                    smallBottomPadding = 0.dp,
                    reduced = true,
                )
            }
        }
        assertLeftToRight(listOf("2", "3", ":", "4", "5", "09"))
    }

    @Test
    fun wideTime12hArabicOrdersDigitsAmPmAndSecondsLeftToRightInRtl() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                DeskWideTime(
                    time = "9:41",
                    amPm = "م",
                    amPmFirst = false,
                    seconds = "05",
                    digitsStyle = TextStyle.Default,
                    smallStyle = TextStyle.Default,
                    smallBottomPadding = 0.dp,
                    reduced = true,
                )
            }
        }
        assertLeftToRight(listOf("9", ":", "4", "1", "م", "05"))
    }

    @Test
    fun wideTimeRespectsAmPmFirstInRtl() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                DeskWideTime(
                    time = "9:41",
                    amPm = "ق.ظ",
                    amPmFirst = true,
                    seconds = null,
                    digitsStyle = TextStyle.Default,
                    smallStyle = TextStyle.Default,
                    smallBottomPadding = 0.dp,
                    reduced = true,
                )
            }
        }
        assertLeftToRight(listOf("ق.ظ", "9", ":", "4", "1"))
    }

    @Test
    fun wideTime12hEnglishUnchangedInLtr() {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                DeskWideTime(
                    time = "9:41",
                    amPm = "PM",
                    amPmFirst = false,
                    seconds = "05",
                    digitsStyle = TextStyle.Default,
                    smallStyle = TextStyle.Default,
                    smallBottomPadding = 0.dp,
                    reduced = true,
                )
            }
        }
        assertLeftToRight(listOf("9", ":", "4", "1", "PM", "05"))
    }

    @Test
    fun bidiControlsAreStrippedFromDigitStringsAndTimeFormats() {
        assertEquals("12:34", deskDigitChars("\u200F12\u200E:34\u061C"))
        assertEquals("١٢:٣٤", deskDigitChars("\u2066١٢:٣٤\u2069"))
        assertEquals("12:34", deskDigitChars("\u202A12:34\u202C"))

        val sampleDate = Date(1_700_000_000_000L)
        val locales = listOf("ar", "ar-EG", "he", "fa", "ur", "en-US").map { Locale.forLanguageTag(it) }
        val bidiRegex = Regex("[\\u061C\\u200E\\u200F\\u202A-\\u202E\\u2066-\\u2069]")
        for (locale in locales) {
            for (h12 in listOf(false, true)) {
                val formats = TimeFormats(locale, h12)
                val time = deskDigitChars(formats.time.format(sampleDate))
                assertTrue("Expected non-empty time for $locale h12=$h12", time.isNotEmpty())
                assertFalse("Unexpected BiDi control in $locale h12=$h12", bidiRegex.containsMatchIn(time))
                assertFalse("Unexpected 'a' in time pattern output for $locale h12=$h12: '$time'", time.contains('a'))
                assertTrue(formats.hours.format(sampleDate).isNotEmpty())
                assertTrue(formats.minutes.format(sampleDate).isNotEmpty())
                assertTrue(formats.seconds.format(sampleDate).isNotEmpty())
                if (h12) assertTrue(formats.amPm.format(sampleDate).isNotEmpty())
            }
        }
    }

    private fun assertTransportOrder(direction: LayoutDirection) {
        val context = RuntimeEnvironment.getApplication()
        val prevLabel = context.getString(R.string.media_previous)
        val playLabel = context.getString(R.string.deck_default_play_pause)
        val nextLabel = context.getString(R.string.media_next)

        compose.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalLayoutDirection provides direction) {
                    Transport(
                        playing = false,
                        gap = 12.dp,
                        graphite = false,
                        onPrevious = {},
                        onPlay = {},
                        onNext = {},
                    )
                }
            }
        }
        val prevX = compose.onNodeWithContentDescription(prevLabel).fetchSemanticsNode().boundsInRoot.left
        val playX = compose.onNodeWithContentDescription(playLabel).fetchSemanticsNode().boundsInRoot.left
        val nextX = compose.onNodeWithContentDescription(nextLabel).fetchSemanticsNode().boundsInRoot.left
        assertTrue("Expected Previous ($prevX) left of Play ($playX) in $direction", prevX < playX)
        assertTrue("Expected Play ($playX) left of Next ($nextX) in $direction", playX < nextX)
    }

    @Test
    fun transportButtonsStayPreviousPlayNextInRtl() = assertTransportOrder(LayoutDirection.Rtl)

    @Test
    fun transportButtonsStayPreviousPlayNextInLtr() = assertTransportOrder(LayoutDirection.Ltr)
}
