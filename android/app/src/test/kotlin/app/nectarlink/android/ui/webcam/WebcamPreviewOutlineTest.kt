// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.webcam

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class WebcamPreviewOutlineTest {
    @Test
    fun `outline inputs match when unchanged and differ on shape, density, font scale, or rtl`() {
        val base = PreviewOutlineInputs(
            shape = RoundedCornerShape(28.dp),
            density = 2.75f,
            fontScale = 1f,
            direction = LayoutDirection.Ltr,
        )
        val same = PreviewOutlineInputs(
            shape = RoundedCornerShape(28.dp),
            density = 2.75f,
            fontScale = 1f,
            direction = LayoutDirection.Ltr,
        )
        assertEquals(base, same)
        assertNotEquals(base, base.copy(shape = RoundedCornerShape(16.dp)))
        assertNotEquals(base, base.copy(density = 3f))
        assertNotEquals(base, base.copy(fontScale = 1.2f))
        assertNotEquals(base, base.copy(direction = LayoutDirection.Rtl))
    }
}
