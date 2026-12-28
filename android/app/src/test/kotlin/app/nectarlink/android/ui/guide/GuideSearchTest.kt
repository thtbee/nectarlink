// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.guide

import android.app.Application
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** The guide's search finds a feature by what it needs too, though the card no longer says it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class GuideSearchTest {

    private fun found(query: String) =
        FeaturesGuideCatalog.filter(RuntimeEnvironment.getApplication(), FeatureArea.All, query).map { it.id }

    @Test
    fun whatAFeatureNeedsFindsIt() {
        assertTrue("sms_mms_messages" in found("SMS"))
        assertTrue("elevated_mode" in found("Shizuku"))
        assertTrue("away_mode_and_usb" in found("battery"))
        assertTrue("connection_doctor" in found("battery"))
        assertTrue("phone_quick_toggles" in found("Do Not Disturb access"))
        for (id in listOf("notification_mirroring", "incoming_calls", "sms_mms_messages", "recent_photos", "phone_as_pc_webcam", "voice_recorder")) {
            assertTrue("$id by permission", id in found("permission"))
        }
        assertTrue("send_files_and_folders" in found("Wi-Fi"))
        assertEquals(emptyList<String>(), found("zzqxv"))
    }

    @Test
    @Config(qualifiers = "de")
    fun itFindsThemInTheAppsLanguageToo() {
        val access = RuntimeEnvironment.getApplication().getString(app.nectarlink.android.R.string.guide_req_notification_access)
        assertTrue("notification_mirroring" in found(access))
    }
}
