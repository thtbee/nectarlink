// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PhotoToShowTest {
    private val windows = listOf("bmp", "gif", "ico", "jpeg", "jpg", "png", "svg", "webp")

    @Test
    fun onlyAFormatThePcCantShowBecomesAJpeg() {
        assertTrue(needsJpegToShow("IMG_1.HEIC", "heic", windows))
        assertTrue(needsJpegToShow("IMG_1.heif", null, windows))
        assertTrue(needsJpegToShow("photo.avif", "avif", windows))
        assertFalse(needsJpegToShow("IMG_1.JPG", "jpg", windows))
        assertFalse(needsJpegToShow("Screenshot.png", "png", windows))
        // Named oddly, its type still says it can be shown.
        assertFalse(needsJpegToShow("IMG_1", "jpg", windows))
        // A PC that reads HEIC (a Mac) gets the file as it is.
        assertFalse(needsJpegToShow("IMG_1.heic", "heic", windows + "heic"))
        // Asked to keep it: always as it is.
        assertFalse(needsJpegToShow("IMG_1.heic", "heic", emptyList()))
    }

    @Test
    fun theJpegKeepsThePhotosName() {
        assertEquals("IMG_1.jpg", jpegNameOf("IMG_1.HEIC"))
        assertEquals("trip.2024.jpg", jpegNameOf("trip.2024.heif"))
        assertEquals("IMG_1.jpg", jpegNameOf("IMG_1"))
        assertEquals(".heic.jpg", jpegNameOf(".heic"))
    }
}
