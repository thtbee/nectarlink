// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.app.Application
import android.os.Environment
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Where received files go: [ReceivedFiles.receiveInto]. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class ReceiveIntoTest {
    private val context = RuntimeEnvironment.getApplication()
    private val cache = context.cacheDir.resolve("received")

    @Suppress("DEPRECATION")
    private val downloads =
        Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS).resolve("Nectarlink")

    @Test
    fun straightIntoDownloadsAndNothingIsLeftOfTheCheck() {
        assertEquals(downloads, ReceivedFiles.receiveInto(context))
        assertFalse("no empty folder before the first file", downloads.exists())

        downloads.mkdirs()
        val mine = downloads.resolve("mine.txt").apply { writeText("mine") }
        assertEquals(downloads, ReceivedFiles.receiveInto(context))
        assertEquals(listOf(mine), downloads.listFiles()?.toList())
    }

    @Test
    fun theCacheWhereDownloadsTakesNoFiles() {
        downloads.parentFile?.mkdirs()
        // A file where the folder has to be.
        downloads.writeText("in the way")
        assertEquals(cache, ReceivedFiles.receiveInto(context))
        assertEquals("in the way", downloads.readText())
    }

    @Test
    @Config(sdk = [29])
    fun theCacheOnAndroid10() {
        assertEquals(cache, ReceivedFiles.receiveInto(context))
        assertFalse(downloads.exists())
    }

    @Test
    fun onlyWhatIsInTheFolderCountsAsInDownloads() {
        assertTrue(ReceivedFiles.isInDownloads(downloads))
        assertTrue(ReceivedFiles.isInDownloads(downloads.resolve("Trip/a.jpg")))
        assertFalse(ReceivedFiles.isInDownloads(downloads.resolveSibling("Nectarlink 2/a.jpg")))
        assertFalse(ReceivedFiles.isInDownloads(cache.resolve("a.jpg")))
    }
}
