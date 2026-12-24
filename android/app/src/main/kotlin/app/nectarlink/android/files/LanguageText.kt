// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

import android.content.Context
import android.view.View
import androidx.core.text.BidiFormatter

/**
 * A name, size or path for a sentence in the app's language. Written from right to left
 * (Persian, Arabic), one in Latin letters takes the digits and marks beside it along, and
 * lands in the wrong place: "Sending to BEE-PC · 3.4 MB" had the size's number beside the
 * name. Set apart, it stays where the sentence has it. As it is in every other language.
 */
internal fun Context.setApart(text: String): String =
    if (text.isNotEmpty() && resources.configuration.layoutDirection == View.LAYOUT_DIRECTION_RTL) {
        BidiFormatter.getInstance(true).unicodeWrap(text)
    } else {
        text
    }

/**
 * A number that stands by itself, in Persian's digits when the app is in Persian: Android
 * writes those only where a text asks for a number. Unchanged in every other language.
 */
internal fun Context.ownDigits(number: String): String =
    if (resources.configuration.locales[0].language == "fa") {
        number.map { if (it in '0'..'9') '\u06F0' + (it - '0') else it }.joinToString("")
    } else {
        number
    }
