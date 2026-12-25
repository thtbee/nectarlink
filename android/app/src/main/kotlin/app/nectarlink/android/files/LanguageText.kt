// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
