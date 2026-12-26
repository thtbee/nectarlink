// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import android.app.Application
import android.content.Intent
import android.media.AudioManager
import android.os.Looper
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PlaybackGuardTest {
    private val app = RuntimeEnvironment.getApplication()
    private var stops = 0
    private val guard = PlaybackGuard(app) { stops++ }

    private fun unplug() {
        app.sendBroadcast(Intent(AudioManager.ACTION_AUDIO_BECOMING_NOISY).setPackage(app.packageName))
        shadowOf(Looper.getMainLooper()).idle()
    }

    @Test
    fun `headphones unplugged stop it, only while it plays`() {
        unplug()
        assertEquals(0, stops)
        guard.begin()
        unplug()
        assertEquals(1, stops)
        guard.end()
        unplug()
        assertEquals(1, stops)
    }

    @Test
    fun `another app or a call taking the sound stops it, a short sound over it doesn't`() {
        guard.begin()
        guard.onFocus(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK)
        guard.onFocus(AudioManager.AUDIOFOCUS_GAIN)
        assertEquals(0, stops)
        guard.onFocus(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT)
        assertEquals(1, stops)
        guard.onFocus(AudioManager.AUDIOFOCUS_LOSS)
        assertEquals(2, stops)
    }
}
