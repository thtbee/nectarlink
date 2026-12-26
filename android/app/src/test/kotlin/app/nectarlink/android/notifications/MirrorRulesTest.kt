// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.Notification
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which of the phone's notifications go to PCs. */
class MirrorRulesTest {

    private fun mirrors(
        own: Boolean = false,
        flags: Int = Notification.FLAG_AUTO_CANCEL,
        category: String? = null,
        mediaSession: Boolean = false,
        live: Boolean = false,
        clearable: Boolean = true,
    ) = NotificationReader.mirrors(own, flags, category, mediaSession, live, clearable)

    @Test
    fun aLocalOnlyMessageGoesToThePc() {
        // #1216: WeChat marks its messages local-only (meant for watches), so none reached the PC.
        assertTrue(mirrors(flags = Notification.FLAG_AUTO_CANCEL or Notification.FLAG_LOCAL_ONLY, category = "msg"))
        assertTrue(mirrors(flags = Notification.FLAG_LOCAL_ONLY))
    }

    @Test
    fun anOrdinaryMessageGoesToThePc() {
        assertTrue(mirrors(category = Notification.CATEGORY_MESSAGE))
    }

    @Test
    fun summariesMediaOngoingAndOurOwnStayOnThePhone() {
        assertFalse("a group summary repeats its children", mirrors(flags = Notification.FLAG_GROUP_SUMMARY))
        assertFalse(mirrors(flags = Notification.FLAG_GROUP_SUMMARY or Notification.FLAG_LOCAL_ONLY))
        assertFalse(mirrors(category = Notification.CATEGORY_TRANSPORT))
        assertFalse(mirrors(mediaSession = true))
        assertFalse(mirrors(flags = Notification.FLAG_ONGOING_EVENT))
        assertFalse(mirrors(flags = Notification.FLAG_FOREGROUND_SERVICE))
        assertFalse(mirrors(clearable = false))
        assertFalse(mirrors(category = Notification.CATEGORY_PROGRESS))
        assertFalse(mirrors(own = true))
    }

    @Test
    fun anOngoingLiveUpdateGoesToThePc() {
        assertTrue(mirrors(flags = Notification.FLAG_ONGOING_EVENT, clearable = false, live = true))
        assertTrue(mirrors(flags = Notification.FLAG_LOCAL_ONLY or Notification.FLAG_ONGOING_EVENT, live = true))
        assertFalse("media stays out even when live", mirrors(mediaSession = true, live = true))
    }
}
