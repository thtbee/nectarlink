// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import android.Manifest
import android.app.AppOpsManager
import android.app.Application
import android.os.Build
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowEnvironment

/** The place photos were taken is asked for with them, and never counts as access to them. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhotoPlaceAccessTest {
    private val app: Application = RuntimeEnvironment.getApplication()
    private val place = Manifest.permission.ACCESS_MEDIA_LOCATION

    @Before
    fun noAllFilesAccess() {
        // There's no such access before Android 11.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        ShadowEnvironment.addExternalDir("emulated-0")
        shadowOf(app.getSystemService(AppOpsManager::class.java)).setMode(
            "android:manage_external_storage", app.applicationInfo.uid, app.packageName, AppOpsManager.MODE_IGNORED,
        )
    }

    private fun allow(vararg permissions: String) = shadowOf(app).grantPermissions(*permissions)

    @Test
    fun itIsAskedForWithThePhotosAndNeverFirst() {
        for (asked in listOf(RecentPhotos.permissions, RecentPhotos.imagePermissions)) {
            assertEquals(Manifest.permission.READ_MEDIA_IMAGES, asked.first())
            assertEquals(place, asked.last())
        }
    }

    @Test
    fun refusedAloneThePhotosAreStillAllAllowed() {
        allow(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
        assertTrue(RecentPhotos.hasFullAccess(app))
        assertTrue(RecentPhotos.hasImageAccess(app))
        assertFalse(RecentPhotos.hasPartialAccess(app))
        assertFalse(RecentPhotos.readsPlaces(app))
    }

    @Test
    fun withOnlySomePhotosItIsNotAllOfThem() {
        allow(place)
        assertFalse("the place alone shows no photos", RecentPhotos.hasAccess(app))
        allow(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED)
        assertTrue(RecentPhotos.hasPartialAccess(app))
        assertFalse(RecentPhotos.hasFullAccess(app))
        assertFalse(RecentPhotos.hasImageAccess(app))
    }

    @Test
    fun itIsAskedForOnceAndOnlyOfThoseWhoAllowedAllPhotosBefore() {
        assertEquals(emptyList<String>(), RecentPhotos.placeToAsk(app).toList())
        // Android would ask which photos again.
        allow(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED)
        assertEquals(emptyList<String>(), RecentPhotos.placeToAsk(app).toList())
        allow(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
        assertEquals(listOf(place), RecentPhotos.placeToAsk(app).toList())
        RecentPhotos.placeAsked(app)
        assertEquals(emptyList<String>(), RecentPhotos.placeToAsk(app).toList())
    }

    @Test
    @Config(sdk = [32])
    fun onAndroid12ItComesWithTheStoragePermission() {
        assertEquals(listOf(Manifest.permission.READ_EXTERNAL_STORAGE, place), RecentPhotos.permissions.toList())
        allow(Manifest.permission.READ_EXTERNAL_STORAGE)
        assertTrue(RecentPhotos.hasFullAccess(app))
        assertFalse(RecentPhotos.readsPlaces(app))
        assertEquals(listOf(place), RecentPhotos.placeToAsk(app).toList())
        allow(place)
        assertTrue(RecentPhotos.readsPlaces(app))
        assertEquals(emptyList<String>(), RecentPhotos.placeToAsk(app).toList())
    }

    @Test
    @Config(sdk = [28])
    fun beforeAndroid10NothingIsBlankedOrAsked() {
        assertEquals(listOf(Manifest.permission.READ_EXTERNAL_STORAGE), RecentPhotos.permissions.toList())
        allow(Manifest.permission.READ_EXTERNAL_STORAGE)
        assertTrue(RecentPhotos.readsPlaces(app))
        assertEquals(emptyList<String>(), RecentPhotos.placeToAsk(app).toList())
    }
}
