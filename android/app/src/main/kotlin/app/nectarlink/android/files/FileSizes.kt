// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

import android.content.Context
import android.icu.text.MeasureFormat
import android.icu.text.NumberFormat
import android.icu.util.Measure
import android.icu.util.MeasureUnit
import android.text.format.Formatter
import android.view.View
import androidx.core.text.BidiFormatter

/**
 * File sizes as the PC app writes them: 1024 bytes to a KB, and a decimal below 10 from MB on.
 * Android's own [Formatter] counts 1000 to a KB, so one file was 1.2 GB here and 1.1 GB there.
 */
internal object FileSizes {
    private val UNITS = listOf(MeasureUnit.KILOBYTE, MeasureUnit.MEGABYTE, MeasureUnit.GIGABYTE, MeasureUnit.TERABYTE)

    /** "4.0 MB", in the language and digits of [context]. */
    fun short(context: Context, bytes: Long): String {
        // ICU spells a byte out where Android writes "B".
        if (bytes < 1024) return Formatter.formatShortFileSize(context, bytes.coerceAtLeast(0))
        var value = bytes / 1024.0
        var unit = 0
        while (value >= 1024 && unit < UNITS.lastIndex) {
            value /= 1024
            unit++
        }
        val decimals = if (unit > 0 && value < 10) 1 else 0
        val config = context.resources.configuration
        val locale = config.locales[0]
        val numbers = NumberFormat.getInstance(locale).apply {
            minimumFractionDigits = decimals
            maximumFractionDigits = decimals
        }
        val text = MeasureFormat.getInstance(locale, MeasureFormat.FormatWidth.SHORT, numbers)
            .format(Measure(value, UNITS[unit]))
        return if (config.layoutDirection == View.LAYOUT_DIRECTION_RTL) BidiFormatter.getInstance(true).unicodeWrap(text) else text
    }
}
