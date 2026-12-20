// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import android.app.Application
import android.content.Context
import android.media.AudioManager
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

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
}
