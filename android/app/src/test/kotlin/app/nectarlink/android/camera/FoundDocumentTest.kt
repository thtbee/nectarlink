// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.camera

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Test

class FoundDocumentTest {
    @Test
    fun `the outline sits on the picture, not on the bars beside it`() {
        // A 3:4 picture in a taller area: bars above and below.
        assertEquals(Rect(0f, 40f, 360f, 520f), fittedPicture(Size(360f, 560f), 3f / 4f))
        // In a wider one, at its sides.
        assertEquals(Rect(200f, 0f, 500f, 400f), fittedPicture(Size(700f, 400f), 3f / 4f))
        assertEquals(Rect(0f, 0f, 0f, 0f), fittedPicture(Size.Zero, 3f / 4f))
    }
}
