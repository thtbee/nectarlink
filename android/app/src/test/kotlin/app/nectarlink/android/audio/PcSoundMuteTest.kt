// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.audio

import android.Manifest
import android.app.Application
import android.app.NotificationManager
import android.content.Intent
import android.media.AudioManager
import android.os.Looper
import org.junit.After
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

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcSoundMuteTest {
    private val app = RuntimeEnvironment.getApplication()

    private fun unplug() {
        app.sendBroadcast(Intent(AudioManager.ACTION_AUDIO_BECOMING_NOISY).setPackage(app.packageName))
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun told() = app.getSystemService(NotificationManager::class.java).activeNotifications.size

    @Before
    fun allowNotifications() = shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)

    @After
    fun reset() {
        PcSoundMute.onPlaying(app, false)
        PcSoundMute.unmute(app)
    }

    @Test
    fun `unplugging headphones mutes the pc's sound until it's wanted aloud`() {
        PcSoundMute.onPlaying(app, true)
        unplug()
        assertTrue(PcSoundMute.muted.value)
        assertEquals(1, told())
        // The song pauses on the PC and goes on: still muted.
        PcSoundMute.onPlaying(app, false)
        PcSoundMute.onPlaying(app, true)
        assertTrue(PcSoundMute.muted.value)

        PcSoundAloudReceiver().onReceive(app, Intent())
        assertFalse(PcSoundMute.muted.value)
        assertEquals(0, told())
    }

    @Test
    fun `sound opened anew mutes again when headphones go`() {
        PcSoundMute.onPlaying(app, true)
        unplug()
        PcSoundMute.unmute(app)
        assertFalse(PcSoundMute.muted.value)
        unplug()
        assertTrue(PcSoundMute.muted.value)
        assertEquals(1, told())
    }

    @Test
    fun `without the pc's sound, unplugging does nothing`() {
        unplug()
        assertFalse(PcSoundMute.muted.value)
    }
}
