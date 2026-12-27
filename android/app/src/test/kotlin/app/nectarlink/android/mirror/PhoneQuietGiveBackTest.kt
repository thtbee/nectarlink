// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.content.Context
import android.content.ContextWrapper
import android.media.AudioDeviceInfo
import android.media.AudioManager
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.AudioDeviceInfoBuilder

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneQuietGiveBackTest {
    @Test
    fun `a volume put back is forgotten`() {
        var calls = 0
        assertTrue(PhoneQuiet.giveBack(0) { calls++ })
        assertEquals(1, calls)
    }

    @Test
    fun `a volume that couldn't go back is kept to try again`() {
        assertFalse(PhoneQuiet.giveBack(0) { throw SecurityException("not now") })
    }

    @Test
    fun `a volume the user turned up stays theirs`() {
        var calls = 0
        assertTrue(PhoneQuiet.giveBack(7) { calls++ })
        assertEquals(0, calls)
    }

    @Test
    fun `quieting a phone already at zero never raises its volume`() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val audio = context.getSystemService(AudioManager::class.java)!!
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 0, 0)

        PhoneQuiet.start(context)
        assertTrue(PhoneQuiet.quiet(context))
        assertEquals(0, audio.getStreamVolume(AudioManager.STREAM_MUSIC))

        PhoneQuiet.end(context)
        assertFalse(PhoneQuiet.quiet(context))
        assertEquals(0, audio.getStreamVolume(AudioManager.STREAM_MUSIC))
    }

    @Test
    fun `quieting lowers a non-zero media volume and restores that level on end`() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val audio = context.getSystemService(AudioManager::class.java)!!
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 5, 0)

        PhoneQuiet.start(context)
        assertTrue(PhoneQuiet.quiet(context))
        assertEquals(0, audio.getStreamVolume(AudioManager.STREAM_MUSIC))

        PhoneQuiet.end(context)
        assertFalse(PhoneQuiet.quiet(context))
        assertEquals(5, audio.getStreamVolume(AudioManager.STREAM_MUSIC))
    }

    @Test
    fun `an app start with no volume to give back asks the sound service nothing`() {
        var asked = 0
        val context = object : ContextWrapper(ApplicationProvider.getApplicationContext()) {
            override fun getApplicationContext(): Context = this

            override fun getSystemService(name: String): Any? {
                if (name == AUDIO_SERVICE) asked++
                return super.getSystemService(name)
            }
        }
        PhoneQuiet.end(context)
        assertEquals(0, asked)
    }

    private fun play(audio: AudioManager, type: Int) =
        shadowOf(audio).setOutputDevices(listOf(AudioDeviceInfoBuilder.newBuilder().setType(type).build()))

    @Test
    @Config(sdk = [32])
    fun `headphones plugged in meanwhile don't cost the speaker its volume`() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val audio = context.getSystemService(AudioManager::class.java)!!
        play(audio, AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 5, 0)
        PhoneQuiet.start(context)

        // Headphones have a volume of their own, which stays.
        play(audio, AudioDeviceInfo.TYPE_WIRED_HEADPHONES)
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 7, 0)
        PhoneQuiet.end(context)
        assertEquals(7, audio.getStreamVolume(AudioManager.STREAM_MUSIC))
        assertFalse(PhoneQuiet.quiet(context))

        // Out again: the speaker is still where it was turned down to.
        play(audio, AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 0, 0)
        PhoneQuiet.end(context)
        assertEquals(5, audio.getStreamVolume(AudioManager.STREAM_MUSIC))
    }

    @Test
    @Config(sdk = [32])
    fun `headphones turned up meanwhile get their volume back too`() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val audio = context.getSystemService(AudioManager::class.java)!!
        play(audio, AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 5, 0)
        PhoneQuiet.start(context)

        play(audio, AudioDeviceInfo.TYPE_WIRED_HEADPHONES)
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 7, 0)
        PhoneQuiet.again(context)
        assertEquals(0, audio.getStreamVolume(AudioManager.STREAM_MUSIC))
        // Turned up once more: what they had before stays noted.
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 1, 0)
        PhoneQuiet.again(context)
        assertEquals(0, audio.getStreamVolume(AudioManager.STREAM_MUSIC))
        PhoneQuiet.end(context)
        assertEquals(7, audio.getStreamVolume(AudioManager.STREAM_MUSIC))

        play(audio, AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, 0, 0)
        PhoneQuiet.end(context)
        assertEquals(5, audio.getStreamVolume(AudioManager.STREAM_MUSIC))
    }
}
