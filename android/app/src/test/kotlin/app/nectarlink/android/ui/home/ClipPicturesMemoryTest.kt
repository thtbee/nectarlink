// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.ui.graphics.ImageBitmap
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/**
 * What Home keeps of clip pictures, for a phone that copies many of them over days:
 * the app ran out of memory holding them (#1621).
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class ClipPicturesMemoryTest {
    private fun clip(detail: String, imageDataUrl: String? = null, available: Boolean = true) = TimelineEntry(
        id = 1L,
        kind = TimelineKind.CLIP,
        deviceId = "pc",
        deviceName = "Desk",
        incoming = true,
        timestamp = 1_700_000_000L,
        title = if (detail.startsWith("image")) "Image clip" else "dinner at eight",
        detail = detail,
        target = "",
        sizeBytes = 0uL,
        durationSecs = 0uL,
        refId = "clip-1",
        clipAvailable = available,
        imageDataUrl = imageDataUrl,
    )

    @Test
    fun previewsOfManyPhotosStayWithinAFewScreenshots() {
        // A history of photos, each decoded as large as a row's preview gets.
        val keys = (1..24).map { "photo-$it" }
        keys.forEach { previewBitmapCache.put(it, ImageBitmap(1439, 1439)) }
        val held = keys.mapNotNull { previewBitmapCache.get(it) }.sumOf { it.width.toLong() * it.height * 4 }
        assertTrue("previews hold $held bytes", held <= 16L * 1024 * 1024)
        // The newest one is still there to show.
        assertTrue(previewBitmapCache.get(keys.last()) != null)
    }

    @Test
    fun aPictureClipIsOneWithoutItsPictureInThePage() {
        // The core leaves pictures out of the phone's timeline page: the detail says it's one.
        assertTrue(isPictureClip(clip("image/png")))
        assertTrue(isPictureClip(clip("image/jpeg", available = false)))
        assertTrue(isPictureClip(clip("text", imageDataUrl = "data:image/png;base64,AAAA")))
        assertFalse(isPictureClip(clip("text")))
        assertFalse(isPictureClip(clip("text").copy(kind = TimelineKind.LINK, detail = "image/png")))
    }
}
