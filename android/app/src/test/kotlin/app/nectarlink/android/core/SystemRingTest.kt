// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.NotificationManager
import android.content.Context
import android.media.AudioAttributes
import android.provider.Settings
import androidx.test.core.app.ApplicationProvider
import app.nectarlink.android.service.ConnectionService
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = android.app.Application::class, sdk = [34])
@ConscryptMode(ConscryptMode.Mode.OFF)
class SystemRingTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val manager = context.getSystemService(NotificationManager::class.java)

    /** A volume that takes changes, or ignores them as Android 17 does in the background. */
    private class Volume(var now: Int, private val min: Int = 1, private val ignored: Boolean = false) {
        val asked = mutableListOf<Int>()

        fun isIgnored() = SystemRing.ignoresVolume(min, { now }, {
            asked += it
            if (!ignored) now = it
        })
    }

    @Before
    fun connected() {
        ConnectionService.runningInForeground = true
    }

    @After
    fun stopped() {
        ConnectionService.runningInForeground = false
    }

    @Test
    fun `the app rings where its volume changes count, and the volume stays as it was`() {
        for (level in 1..7) {
            val volume = Volume(level)
            assertFalse(volume.isIgnored())
            assertEquals(level, volume.now)
        }
    }

    @Test
    fun `android rings where it ignores the app, also at the lowest and the highest volume`() {
        for (level in 1..7) assertTrue(Volume(level, ignored = true).isIgnored())
    }

    @Test
    fun `do not disturb's silence isn't touched and isn't taken for a mute`() {
        val volume = Volume(0)
        assertFalse(volume.isIgnored())
        assertEquals(emptyList<Int>(), volume.asked)
    }

    @Test
    fun `android's ring is the alarm sound, on the alarm volume, without a vibration of its own`() {
        val id = SystemRing.channel(context, null)
        val channel = manager.getNotificationChannel(id)
        assertEquals(Settings.System.DEFAULT_ALARM_ALERT_URI, channel.sound)
        assertEquals(AudioAttributes.USAGE_ALARM, channel.audioAttributes.usage)
        assertFalse(channel.shouldVibrate())
        // Today's channel is silent, and a channel's sound can't be changed later.
        assertNotEquals("ringing", id)
    }

    @Test
    fun `a picked sound that can't be opened leaves the alarm sound`() {
        assertEquals(SystemRing.channel(context, null), SystemRing.channel(context, "content://media/gone/1"))
        assertEquals(SystemRing.channel(context, null), SystemRing.channel(context, "file:///sdcard/ring.ogg"))
    }

    @Test
    fun `each picked sound has a channel of its own`() {
        val sounds = listOf("content://media/one", "content://media/two")
        assertNotEquals(SystemRing.channelId(sounds[0]), SystemRing.channelId(sounds[1]))
        assertEquals(SystemRing.channelId(null), SystemRing.channelId(sounds[0]).substringBefore(':'))
    }

    @Test
    fun `the app's own player stays when a notification couldn't be heard`() {
        val id = SystemRing.channel(context, null)
        manager.getNotificationChannel(id).importance = NotificationManager.IMPORTANCE_LOW
        assertNull(SystemRing.channel(context, null))
        manager.getNotificationChannel(id).importance = NotificationManager.IMPORTANCE_HIGH

        shadowOf(manager).setNotificationsEnabled(false)
        assertNull(SystemRing.channel(context, null))
        shadowOf(manager).setNotificationsEnabled(true)

        ConnectionService.runningInForeground = false
        assertNull(SystemRing.channel(context, null))
    }
}
