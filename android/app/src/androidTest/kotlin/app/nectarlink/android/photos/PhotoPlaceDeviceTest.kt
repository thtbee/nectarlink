// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import android.Manifest
import android.content.Intent
import android.graphics.Bitmap
import android.media.ExifInterface
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import androidx.test.filters.SdkSuppress
import androidx.test.platform.app.InstrumentationRegistry
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.core.FileToSend
import java.io.ByteArrayInputStream
import java.io.File
import kotlin.math.abs
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A picture another app made goes to a PC with the place it was taken. Android blanks that in
 * what an app without ACCESS_MEDIA_LOCATION reads, and says nothing.
 */
@SdkSuppress(minSdkVersion = Build.VERSION_CODES.Q)
class PhotoPlaceDeviceTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private val name = "nectarlink-place-${System.currentTimeMillis()}.jpg"

    /** Runs [command] as the shell, another app to Android, to its end. */
    private fun shell(command: String): String =
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command))
            .use { it.readBytes().decodeToString() }

    private fun <T : Any> waitFor(what: String, seconds: Int, found: () -> T?): T {
        val end = SystemClock.elapsedRealtime() + seconds * 1000L
        while (true) {
            found()?.let { return it }
            check(SystemClock.elapsedRealtime() < end) { "waited $seconds s for: $what" }
            SystemClock.sleep(250)
        }
    }

    /** Where [photo] says it was taken; what's left of a blanked place can read as numbers that are none. */
    private fun placeIn(photo: ByteArray): FloatArray? {
        val place = FloatArray(2)
        return place.takeIf { ExifInterface(ByteArrayInputStream(photo)).getLatLong(it) }
    }

    /** Whether [photo] was taken where the test's picture was: 48.858 north, 2.294 east. */
    private fun hasThePlace(photo: ByteArray): Boolean =
        placeIn(photo)?.let { abs(it[0] - 48.858f) < 0.01f && abs(it[1] - 2.294f) < 0.01f } == true

    /** What a PC gets for [id]. */
    private fun sent(id: String): ByteArray {
        val file = RecentPhotos.open(context, id) as FileToSend.Fd
        return ParcelFileDescriptor.AutoCloseInputStream(ParcelFileDescriptor.adoptFd(file.fd)).use { it.readBytes() }
    }

    @Test
    fun anotherAppsPictureArrivesWithThePlaceItWasTaken() {
        val made = File(context.externalCacheDir, name)
        made.outputStream().use { out ->
            Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.JPEG, 90, out)
        }
        ExifInterface(made.path).apply {
            setAttribute(ExifInterface.TAG_GPS_LATITUDE, "48/1,51/1,30/1")
            setAttribute(ExifInterface.TAG_GPS_LATITUDE_REF, "N")
            setAttribute(ExifInterface.TAG_GPS_LONGITUDE, "2/1,17/1,40/1")
            setAttribute(ExifInterface.TAG_GPS_LONGITUDE_REF, "E")
            saveAttributes()
        }
        val original = made.readBytes()
        assertTrue("the picture made for the test has its place", hasThePlace(original))
        val pictures = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES)
        val there = File(pictures, name)
        try {
            shell("mkdir -p $pictures")
            shell("cp $made $there")
            shell("am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://$there")

            // As someone who allowed Photos in 0.1.7: everything but the place.
            val others = setOf(Manifest.permission.ACCESS_MEDIA_LOCATION, Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED)
            RecentPhotos.permissions.filterNot { it in others }.forEach {
                instrumentation.uiAutomation.grantRuntimePermission(context.packageName, it)
            }
            val id = waitFor("the picture in the gallery", 60) {
                RecentPhotos.list(context, null, null, "", 50).firstOrNull { it.name == name && it.size > 0u }?.id
            }
            assertTrue(RecentPhotos.hasFullAccess(context))
            assertFalse("the place isn't allowed yet", RecentPhotos.readsPlaces(context))
            val blanked = sent(id)
            assertFalse("Android blanks it until then, but it read ${placeIn(blanked)?.toList()}", hasThePlace(blanked))
            assertEquals("and says nothing", original.size, blanked.size)

            // Opening the app asks for it, and Android gives it without a question.
            context.startActivity(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            waitFor("the place, without a tap", 60) { true.takeIf { RecentPhotos.readsPlaces(context) } }
            // Android's media provider hears of it a moment later.
            runCatching { waitFor("the whole picture", 15) { true.takeIf { sent(id).contentEquals(original) } } }
            assertArrayEquals("the PC gets the picture as it is", original, sent(id))
        } finally {
            shell("input keyevent KEYCODE_HOME")
            shell("rm -f $there")
            made.delete()
        }
    }
}
