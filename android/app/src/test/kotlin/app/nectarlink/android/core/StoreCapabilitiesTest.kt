// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class StoreCapabilitiesTest {
    @Test
    fun the_play_build_says_to_confirm_a_delete_on_the_phone_only_from_android_11() {
        for (sdk in 26..29) {
            // Android 8 to 10: no trash request, so nothing would show on the phone.
            assertFalse(StoreCapabilities.photosDeleteAsk(photoAccess = true, play = true, sdk = sdk))
        }
        assertTrue(StoreCapabilities.photosDeleteAsk(photoAccess = true, play = true, sdk = 30))
        assertTrue(StoreCapabilities.photosDeleteAsk(photoAccess = true, play = true, sdk = 37))
        assertFalse(StoreCapabilities.photosDeleteAsk(photoAccess = false, play = true, sdk = 37))
        // The other builds delete with All files access instead.
        assertFalse(StoreCapabilities.photosDeleteAsk(photoAccess = true, play = false, sdk = 37))
    }

    @Test
    fun the_play_build_never_offers_sensitive_notifications_on_the_strength_of_an_app_op() {
        // Android 15 and later hide them unless the app op is allowed: a Play
        // install over a GitHub one may still have it, and doesn't offer it.
        assertFalse(StoreCapabilities.notifySensitive(notificationAccess = true, readsSensitive = true, play = true, sdk = 35))
        assertFalse(StoreCapabilities.notifySensitive(notificationAccess = true, readsSensitive = true, play = true, sdk = 37))
        // Below Android 15 nothing is hidden.
        assertTrue(StoreCapabilities.notifySensitive(notificationAccess = true, readsSensitive = true, play = true, sdk = 34))
        assertFalse(StoreCapabilities.notifySensitive(notificationAccess = false, readsSensitive = true, play = true, sdk = 34))
    }

    @Test
    fun the_other_builds_offer_them_whenever_the_listener_gets_them() {
        assertTrue(StoreCapabilities.notifySensitive(notificationAccess = true, readsSensitive = true, play = false, sdk = 37))
        assertFalse(StoreCapabilities.notifySensitive(notificationAccess = true, readsSensitive = false, play = false, sdk = 37))
        assertFalse(StoreCapabilities.notifySensitive(notificationAccess = false, readsSensitive = true, play = false, sdk = 37))
    }
}
