// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wallpaper

import app.nectarlink.android.core.OemBrand
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneWallpaperTest {
    private val android12 = 32
    private val android13 = 33

    /** A red sun on black, blurred by OxygenOS, and the phone's first wallpaper that Android gave for it. */
    @Test
    fun anotherWallpaperThanTheOneShownIsKnownByItsColours() {
        val shown = listOf(0x101012, 0xc02030)
        val builtIn = listOf(0x5a8ca0, 0x9a6a3a, 0xc8d8dc)
        assertFalse(PhoneWallpaper.mayBeSame(shown, builtIn))
        assertTrue(PhoneWallpaper.mayBeSame(shown, shown))
        // Dimmed, or a part of a wide one.
        assertTrue(PhoneWallpaper.mayBeSame(listOf(0x3c5e6c), builtIn))
        assertTrue(PhoneWallpaper.mayBeSame(listOf(0xffffff, 0x5a8ca0), builtIn))
        // Not known: it's sent as before.
        assertTrue(PhoneWallpaper.mayBeSame(emptyList(), builtIn))
        assertTrue(PhoneWallpaper.mayBeSame(shown, emptyList()))
    }

    /** The lock screen's picture is another one for many people: it goes only when it's surely the same. */
    @Test
    fun theLockScreensPictureCountsOnlyWhenItsClearlyTheSame() {
        val shown = listOf(0x101012, 0xc02030)
        assertTrue(PhoneWallpaper.isSame(shown, listOf(0x1a1a1c, 0xd02838)))
        assertFalse(PhoneWallpaper.isSame(shown, listOf(0x5a8ca0, 0x101012)))
        assertFalse(PhoneWallpaper.isSame(shown, listOf(0x5a8ca0, 0x9a6a3a)))
        // Another dark one, and the same two colours the other way round.
        assertFalse(PhoneWallpaper.isSame(shown, listOf(0x1c1a18, 0x8a6a50)))
        assertTrue(PhoneWallpaper.isSame(shown, listOf(0xd02838, 0x1a1a1c)))
        assertFalse(PhoneWallpaper.isSame(emptyList(), shown))
        assertFalse(PhoneWallpaper.isSame(shown, emptyList()))
    }

    @Test
    fun aWallpaperWithAFileIsDoubtedOnlyWhereItsMakerDrawsItsOwn() {
        assertTrue(PhoneWallpaper.mayBeAnother(ownFile = false, OemBrand.PIXEL))
        assertTrue(PhoneWallpaper.mayBeAnother(ownFile = true, OemBrand.ONEPLUS))
        assertTrue(PhoneWallpaper.mayBeAnother(ownFile = true, OemBrand.OPPO_REALME))
        for (brand in OemBrand.entries - OemBrand.ONEPLUS - OemBrand.OPPO_REALME) {
            assertFalse(brand.name, PhoneWallpaper.mayBeAnother(ownFile = true, brand))
        }
    }

    @Test
    fun samsungLayeredAndImageWallpaperServicesAreNotTreatedAsLive() {
        assertFalse(PhoneWallpaper.isLiveService(null, null))
        assertFalse(
            PhoneWallpaper.isLiveService(
                "com.samsung.android.wallpaper.live",
                "com.samsung.android.wallpaper.live.layered.LayeredWallpaperService",
            ),
        )
        assertFalse(
            PhoneWallpaper.isLiveService(
                "com.android.systemui",
                "com.android.systemui.wallpapers.ImageWallpaper",
            ),
        )
        assertTrue(
            PhoneWallpaper.isLiveService(
                "io.wallpaperengine.weclient",
                "io.wallpaperengine.weclient.WallpaperService",
            ),
        )
        assertTrue(
            PhoneWallpaper.isLiveService(
                "net.nurik.roman.muzei",
                "com.google.android.apps.muzei.MuzeiWallpaperService",
            ),
        )
    }

    @Test
    fun aLiveWallpaperIsNeverSentWhateverTheAccess() {
        for (sdk in listOf(26, android12, android13, 36)) {
            for (play in listOf(false, true)) {
                assertEquals(
                    PhoneWallpaper.LIVE,
                    PhoneWallpaper.blockedBy(sdk, play, live = true, allFilesAccess = true, photosPermission = true),
                )
            }
        }
    }

    @Test
    fun fromAndroid13ItNeedsAllFilesAccessWhichThePlayBuildNeverHas() {
        assertNull(PhoneWallpaper.blockedBy(android13, play = false, live = false, allFilesAccess = true, photosPermission = false))
        assertEquals(
            PhoneWallpaper.ACCESS,
            PhoneWallpaper.blockedBy(android13, play = false, live = false, allFilesAccess = false, photosPermission = true),
        )
        assertEquals(
            PhoneWallpaper.STORE,
            PhoneWallpaper.blockedBy(android13, play = true, live = false, allFilesAccess = true, photosPermission = true),
        )
    }

    @Test
    fun beforeAndroid13ThePhotosPermissionIsEnoughInEveryBuild() {
        for (play in listOf(false, true)) {
            assertNull(PhoneWallpaper.blockedBy(android12, play, live = false, allFilesAccess = false, photosPermission = true))
            assertEquals(
                PhoneWallpaper.ACCESS,
                PhoneWallpaper.blockedBy(android12, play, live = false, allFilesAccess = true, photosPermission = false),
            )
        }
    }

    @Test
    fun thePictureKeepsTheScreensShapeInsideTheBox() {
        // A 1080 x 2400 phone (9:20): as tall as allowed, narrower than allowed.
        assertEquals(351 to 780, PhoneWallpaper.targetSize(1080, 2400))
        // Held sideways, it's the same picture.
        assertEquals(351 to 780, PhoneWallpaper.targetSize(2400, 1080))
        // A squarer tablet fills the width instead.
        val (w, h) = PhoneWallpaper.targetSize(1600, 2560)
        assertEquals(360, w)
        assertEquals(576, h)
        // Never past the box, and something sensible with no screen size.
        assertEquals(360 to 780, PhoneWallpaper.targetSize(0, 0))
        val (tw, th) = PhoneWallpaper.targetSize(720, 1560)
        assertTrue(tw <= PhoneWallpaper.MAX_WIDTH && th <= PhoneWallpaper.MAX_HEIGHT)
    }

    @Test
    fun aWideWallpaperIsCutFromItsMiddle() {
        // A scrolling wallpaper twice the screen's width.
        val crop = PhoneWallpaper.cropRect(2160, 2400, 360, 800)
        assertEquals(Crop(540, 0, 1620, 2400), crop)
        // A tall one loses its top and bottom.
        assertEquals(Crop(0, 100, 1000, 2100), PhoneWallpaper.cropRect(1000, 2200, 100, 200))
        // The right shape already: all of it.
        assertEquals(Crop(0, 0, 1080, 2400), PhoneWallpaper.cropRect(1080, 2400, 351, 780))
        assertEquals(Crop(0, 0, 0, 0), PhoneWallpaper.cropRect(0, 100, 10, 10))
    }

    @Test
    fun aBigFileIsDecodedSmallerButNeverBelowWhatsNeeded() {
        // 4320 x 9600 cut to 351 x 780: an eighth is still 540 x 1200.
        assertEquals(8, PhoneWallpaper.sampleSize(4320, 9600, 351, 780))
        // Already small: whole.
        assertEquals(1, PhoneWallpaper.sampleSize(400, 800, 351, 780))
        for ((sw, sh) in listOf(1080 to 2400, 2160 to 2400, 3000 to 3000, 1440 to 3200)) {
            val sample = PhoneWallpaper.sampleSize(sw, sh, 351, 780)
            val crop = PhoneWallpaper.cropRect(sw, sh, 351, 780)
            assertTrue("$sw x $sh at 1/$sample", crop.width / sample >= 351 && crop.height / sample >= 780 || sample == 1)
        }
    }

    @Test
    fun theFirstQualityThatFitsIsSentAndNoneIfNothingDoes() {
        val big = ByteArray(PhoneWallpaper.MAX_BYTES + 1)
        val fits = ByteArray(PhoneWallpaper.MAX_BYTES)
        val smaller = ByteArray(1_000)
        assertArrayEquals(fits, PhoneWallpaper.firstThatFits(sequenceOf(big, fits, smaller)))
        assertNull(PhoneWallpaper.firstThatFits(sequenceOf(big, big)))
        // Qualities fall, so a smaller picture comes later.
        assertEquals(PhoneWallpaper.QUALITIES.sortedDescending(), PhoneWallpaper.QUALITIES)
    }

    @Test
    fun theLimitsMatchTheCore() {
        // nectarlink-protocol messages::wallpaper::{MAX_BYTES, MAX_SIDE}.
        assertEquals(80 * 1024, PhoneWallpaper.MAX_BYTES)
        assertEquals(780, maxOf(PhoneWallpaper.MAX_WIDTH, PhoneWallpaper.MAX_HEIGHT))
        assertEquals("wallpaper.send", PhoneWallpaper.CAPABILITY)
    }

    @Test
    fun `colour reports with the same wallpaper read it again only now and then`() {
        val fallback = PhoneWallpaper.COLORS_FALLBACK_MS
        // The first report always counts.
        assertTrue(PhoneWallpaper.colorsChangeCounts(7, null, 1_000L, 0L))
        // The same wallpaper reported again and again, as some phones do: ignored...
        assertFalse(PhoneWallpaper.colorsChangeCounts(7, 7, 2_000L, 1_000L))
        assertFalse(PhoneWallpaper.colorsChangeCounts(7, 7, fallback, 1_000L))
        // ...until the fallback has passed.
        assertTrue(PhoneWallpaper.colorsChangeCounts(7, 7, 1_000L + fallback, 1_000L))
        // A new wallpaper counts at once.
        assertTrue(PhoneWallpaper.colorsChangeCounts(8, 7, 2_000L, 1_000L))
        // An ID the phone won't give only counts at the fallback pace.
        assertFalse(PhoneWallpaper.colorsChangeCounts(null, 7, 2_000L, 1_000L))
        assertFalse(PhoneWallpaper.colorsChangeCounts(null, null, 2_000L, 1_000L))
        assertTrue(PhoneWallpaper.colorsChangeCounts(null, null, 1_000L + fallback, 1_000L))
    }
}
