// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import android.Manifest
import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.Bundle
import android.os.CancellationSignal
import android.provider.MediaStore
import app.nectarlink.core.ReadFailure
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowContentResolver

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class RecentPhotosListTest {
    private val context: Application = RuntimeEnvironment.getApplication()

    /** One video; what images answer is up to the test. */
    private class Media(val images: () -> Cursor?) : ContentProvider() {
        override fun onCreate() = true
        private fun answer(uri: Uri, projection: Array<out String>?): Cursor? {
            if (uri.path.orEmpty().contains("images")) return images()
            return MatrixCursor(projection.orEmpty()).apply {
                addRow(projection.orEmpty().map { if (it == MediaStore.MediaColumns.DISPLAY_NAME) "clip.mp4" else 7L })
            }
        }
        override fun query(uri: Uri, projection: Array<out String>?, args: Bundle?, signal: CancellationSignal?) =
            answer(uri, projection)
        override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, order: String?) =
            answer(uri, projection)
        override fun getType(uri: Uri): String? = null
        override fun insert(uri: Uri, values: ContentValues?): Uri? = null
        override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
        override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0
    }

    private fun provide(images: () -> Cursor?) =
        ShadowContentResolver.registerProviderInternal(MediaStore.AUTHORITY, Media(images))

    @Before
    fun allow() {
        shadowOf(context).grantPermissions(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
    }

    @Test
    fun photosThatCantBeReadAreAnErrorAndNotAShortList() {
        // Android's media process is restarting: the videos alone would look like all there is.
        for (images in listOf<() -> Cursor?>({ throw IllegalStateException("gone") }, { null })) {
            provide(images)
            assertTrue(runCatching { RecentPhotos.list(context, null, null, "", 50) }.exceptionOrNull() is ReadFailure.Failed)
            assertTrue(runCatching { RecentPhotos.albums(context) }.exceptionOrNull() is ReadFailure.Failed)
        }
    }

    @Test
    fun noPhotosAndPhotosNotAllowedStillListTheVideos() {
        for (images in listOf<() -> Cursor?>({ MatrixCursor(arrayOf("_id")) }, { throw SecurityException("no") })) {
            provide(images)
            assertEquals(listOf("video:7"), RecentPhotos.list(context, null, null, "", 50).map { it.id })
        }
    }

    @Test
    fun aClockThatWasAheadDoesntHideNewPhotos() {
        val now = 1_800_000_000L
        // As ever: on from the last photo, by its date and then its ID.
        assertEquals(RecentPhotos.Companion.NewSince(now - 500, 42, now + 10), RecentPhotos.newSince(now - 500, 42, now))
        // The last one is dated next month.
        val ahead = RecentPhotos.newSince(now + 2_592_000, 42, now)
        assertTrue("a photo taken a moment ago is new", ahead.after < now - 2)
        assertTrue("the one from next month isn't told again", ahead.until < now + 2_592_000)
    }
}
