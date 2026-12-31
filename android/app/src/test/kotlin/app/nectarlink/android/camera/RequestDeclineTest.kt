// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.camera

import android.Manifest
import android.app.Application
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.os.Bundle
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.android.webcam.WebcamDeclineReceiver
import app.nectarlink.android.webcam.WebcamRequest
import app.nectarlink.android.webcam.WebcamRequests
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** A PC's camera request says no to the PC when it's swiped away, times out, or gets Not now. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class RequestDeclineTest {
    private val app = RuntimeEnvironment.getApplication()

    @Before
    fun allowNotifications() = shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)

    private fun posted() = app.getSystemService(NotificationManager::class.java).activeNotifications.single().notification

    @Test
    fun aWebcamRequestSwipedAwayTellsThePc() {
        WebcamRequests.show(app, WebcamRequest("pc"), "Desk")
        val swiped = shadowOf(posted().deleteIntent)
        assertEquals(WebcamDeclineReceiver::class.java.name, swiped.savedIntent.component?.className)
        assertEquals("pc", swiped.savedIntent.getStringExtra(WebcamDeclineReceiver.EXTRA_PC))
        assertEquals(posted().deleteIntent, posted().actions.last().actionIntent)
    }

    /** Android keeps one PendingIntent for all that differ only in their extras: a chat's opens NectarLink too. */
    @Test
    fun aCameraRequestAndAnotherNotificationOfThatPcStayApart() {
        fun other() = PendingIntent.getActivity(
            app, "pc".hashCode(), Intent(app, MainActivity::class.java).putExtra("open_chat", "pc"),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val chat = other()
        WebcamRequests.show(app, WebcamRequest("pc"), "Desk")
        assertFalse(shadowOf(chat).savedIntent.hasExtra("webcam_auto_start"))
        other()
        val start = shadowOf(posted().contentIntent).savedIntent
        assertTrue(start.hasExtra("webcam_auto_start") && !start.hasExtra("open_chat"))
    }

    @Test
    fun aPhotoRequestStaysWithItsPc() {
        ContinuityCameraRequests.show(app, "pc", "request-1", "photo", "Desk")
        val first = posted()
        ContinuityCameraRequests.show(app, "other", "request-1", "scan", "Laptop")
        for (intent in listOf(first.contentIntent, first.deleteIntent)) {
            assertEquals("pc", shadowOf(intent).savedIntent.getStringExtra(ContinuityCameraRequests.EXTRA_PC_ID))
        }
    }

    /** Android takes one question at a time: a second one would come back as a no at once. */
    @Test
    fun turningThePhoneDoesntAskForTheCameraAgain() {
        val request = Intent(app, ContinuityCameraActivity::class.java)
            .putExtra(ContinuityCameraRequests.EXTRA_PC_ID, "pc")
            .putExtra(ContinuityCameraRequests.EXTRA_REQUEST_ID, "request-1")
        fun asked(saved: Bundle?) = shadowOf(
            Robolectric.buildActivity(ContinuityCameraActivity::class.java, request).create(saved).get(),
        ).lastRequestedPermission
        assertEquals(listOf(Manifest.permission.CAMERA), asked(null).requestedPermissions.toList())
        assertNull(asked(Bundle()))
        ContinuityCameraRequests.leaveScreen("pc")
    }

    @Test
    fun aPhotoRequestSwipedAwayTellsThePcWhichOne() {
        ContinuityCameraRequests.show(app, "pc", "request-1", "scan", "Desk")
        val swiped = shadowOf(posted().deleteIntent).savedIntent
        assertEquals(ContinuityCameraDeclineReceiver::class.java.name, swiped.component?.className)
        assertEquals("request-1", swiped.getStringExtra(ContinuityCameraRequests.EXTRA_REQUEST_ID))
        assertEquals(posted().deleteIntent, posted().actions.last().actionIntent)
    }
}
