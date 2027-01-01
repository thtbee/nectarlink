// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.content.Intent
import app.nectarlink.android.R
import org.junit.After
import org.junit.Assert.assertEquals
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
import org.robolectric.shadows.ShadowToast

/** A phone that comes without Android's screen capture prompt, or has it turned off (#1711). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class MirrorNoPromptTest {
    private val refused = mutableListOf<String>()
    private val tellPc = MirrorConsentActivity.onRefused

    @Before
    fun listen() {
        MirrorConsentActivity.onRefused = { _, pc -> refused += pc }
    }

    @After
    fun stopListening() {
        MirrorConsentActivity.onRefused = tellPc
    }

    @Test
    fun `it says so and closes`() {
        val app = RuntimeEnvironment.getApplication()
        // Starting what isn't there throws, as on a phone.
        shadowOf(app).checkActivities(true)
        val asked = MirrorRequest(pcId = "pc", maxSize = 1920, fps = 60, bitrate = 8_000_000, audio = false)
        val screen = Robolectric.buildActivity(MirrorConsentActivity::class.java, asked.toIntent(Intent())).setup().get()
        assertTrue(screen.isFinishing)
        assertEquals(listOf("pc"), refused)
        assertEquals(app.getString(R.string.mirror_no_prompt), ShadowToast.getTextOfLatestToast())
    }
}
