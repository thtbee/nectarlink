// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class WindowShapeTest {
    // A Galaxy A35's screen.
    private val phoneW = 1080
    private val phoneH = 2340

    private fun fit(w: Int, h: Int, max: Int = 1920) = WindowShape.fit(w, h, max, phoneW, phoneH)

    private fun assertAligned(size: Pair<Int, Int>) {
        assertEquals("width $size", 0, size.first % 16)
        assertEquals("height $size", 0, size.second % 16)
    }

    @Test
    fun aWindowSizedByThePcIsKeptToTheNearestSixteen() {
        assertEquals(1920 to 1008, WindowShape.exact(1920, 1008, 1920))
        assertEquals(848 to 1728, WindowShape.exact(842, 1722, 1920))
        // Scaled down to the phone's limit first.
        assertEquals(1920 to 1008, WindowShape.exact(3840, 2018, 1920))
        assertEquals(240 to 960, WindowShape.exact(100, 960, 1920))
    }

    @Test
    fun aWindowLikeThePhoneGetsThePhonesExactShape() {
        // Rounding 1080x2340 to multiples of 16 gave 880x1920 (2.18), which
        // Samsung's Camera refused to start on.
        val size = fit(1080, 2340)
        assertEquals(864 to 1872, size)
        assertEquals(2340.0 / 1080, size.second.toDouble() / size.first, 1e-9)
    }

    @Test
    fun theCrashingSizesBecomeExactShapes() {
        for ((w, h) in listOf(1920 to 880, 1472 to 672, 672 to 1472)) {
            val (fw, fh) = fit(w, h)
            assertEquals("$w x $h keeps its orientation", w > h, fw > fh)
            assertEquals(13.0 / 6, maxOf(fw, fh).toDouble() / minOf(fw, fh), 1e-9)
            assertAligned(fw to fh)
            assertTrue("fits $w x $h", fw <= w && fh <= h)
        }
    }

    @Test
    fun commonShapesStayExact() {
        assertEquals(1792 to 1008, fit(1920, 1080)) // 16:9
        assertEquals(1024 to 768, fit(1024, 768)) // 4:3
        assertEquals(800 to 800, fit(810, 800)) // nearly square
    }

    @Test
    fun aLargeWindowIsScaledToTheLimitAndASmallOneStaysUsable() {
        val big = fit(3840, 2160, max = 1280)
        assertTrue(big.first <= 1280 && big.second <= 1280)
        assertEquals(16.0 / 9, big.first.toDouble() / big.second, 1e-9)
        val small = fit(100, 100)
        assertTrue(small.first >= 240 && small.second >= 240)
        assertAligned(small)
    }

    @Test
    fun inputCoordinatesAndScrollDeltasClampOvershootWithinScreenBounds() {
        val (x0, y0) = clampScreenPoint(-0.4f, -0.5f, 1080f, 2340f)
        assertEquals(0f, x0, 0f)
        assertEquals(0f, y0, 0f)

        val (x1, y1) = clampScreenPoint(1.4f, 1.5f, 1080f, 2340f)
        assertEquals(1079f, x1, 0f)
        assertEquals(2339f, y1, 0f)

        val dxLeftEdge = clampScrollDelta(1f, -500f, 1080f)
        assertEquals(0f, dxLeftEdge, 0f)
        val dxRightEdge = clampScrollDelta(1079f, 500f, 1080f)
        assertEquals(0f, dxRightEdge, 0f)
    }

    @Test
    fun pcDpiMatchesWhenUncappedAndScalesDownWithMaxSize() {
        // 1200x800 logical at 150% (1800x1200, 240 dpi) fits within Balanced (1920).
        assertEquals(240, WindowShape.resizeDpi(1800, 1200, maxSize = 1920, askedDpi = 240, baseDpi = 352, zoom = 100))
        // Smoother (1280) scales pixels by 1280/1800 and scales density by the same ratio.
        assertEquals(171, WindowShape.resizeDpi(1800, 1200, maxSize = 1280, askedDpi = 240, baseDpi = 352, zoom = 100))
        // Already capped by PC at 1920x1152 (154 dpi), then capped again by Smoother (1280).
        assertEquals(103, WindowShape.resizeDpi(1920, 1152, maxSize = 1280, askedDpi = 154, baseDpi = 352, zoom = 100))
        // Extremes clamp to Android's safe density bounds.
        assertEquals(72, WindowShape.resizeDpi(1920, 1200, maxSize = 960, askedDpi = 80, baseDpi = 352, zoom = 100))
        assertEquals(1000, WindowShape.resizeDpi(800, 600, maxSize = 1920, askedDpi = 1200, baseDpi = 352, zoom = 100))
    }

    @Test
    fun missingDpiKeepsPhoneDensityScaledByZoom() {
        // Older PCs and Flex mode off omit dpi and keep phone-derived density * zoom.
        assertEquals(352, WindowShape.resizeDpi(1800, 1200, maxSize = 1920, askedDpi = null, baseDpi = 352, zoom = 100))
        assertEquals(281, WindowShape.resizeDpi(1800, 1200, maxSize = 1920, askedDpi = null, baseDpi = 352, zoom = 80))
        assertEquals(72, WindowShape.resizeDpi(800, 600, maxSize = 1920, askedDpi = null, baseDpi = 120, zoom = 50))
    }

    @Test
    fun flexModeOffGetsThePhonesOwnSizeAndDensity() {
        val limit = WindowShape.maxSize(4096)
        assertEquals(Triple(1080, 2340, 440), WindowShape.phoneOwn(limit, 1080, 2340, 440))
        // Upright however the phone is held, with sides an encoder takes.
        assertEquals(Triple(1080, 2408, 480), WindowShape.phoneOwn(limit, 2409, 1081, 480))
        // Every other window is limited as before.
        assertEquals(1920, WindowShape.maxSize(1920))
        assertEquals(1920, WindowShape.maxSize(2400))
        assertEquals(320, WindowShape.maxSize(100))
        assertEquals(null, WindowShape.phoneOwn(1920, 1080, 2340, 440))
    }

    @Test
    fun zoomingAWindowOfFixedSizeKeepsItsSize() {
        // Rounding to encoder steps would make it 1088x2336 and restart the picture.
        assertEquals(1080 to 2340, WindowShape.unchanged(1080, 2340, shown = 1080 to 2340, asked = 1080 to 2340))
        // The encoder made the picture smaller; the window is still the size asked for.
        assertEquals(1440 to 3120, WindowShape.unchanged(1104, 2400, shown = 1104 to 2400, asked = 1440 to 3120))
        // Turned with its app.
        assertEquals(2340 to 1080, WindowShape.unchanged(2340, 1080, shown = 2340 to 1080, asked = 1080 to 2340))
        assertEquals(null, WindowShape.unchanged(800, 600, shown = 1080 to 2340, asked = 1080 to 2340))
    }
}
