// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.media.AudioManager
import app.nectarlink.android.media.ACTION_STREAM_DEVICES_CHANGED
import app.nectarlink.android.media.ACTION_VOLUME_CHANGED
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.media.PhoneMedia
import app.nectarlink.core.MediaAction
import app.nectarlink.core.MediaPlayer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MediaCenterTest {
    private fun player(id: String, playing: Boolean) = MediaPlayer(
        id = id,
        app = "App",
        title = id,
        artist = null,
        album = null,
        playing = playing,
        duration = null,
        position = null,
        actions = listOf(MediaAction.PLAY, MediaAction.PAUSE),
        artKey = null,
        art = null,
    )

    @Test
    fun playingPlayersComeFirstFromThePcsAndThePhone() {
        val pc = listOf(
            PcMedia.Player("pc", "Desk", player("paused-pc", false), null, 0),
            PcMedia.Player("pc", "Desk", player("playing-pc", true), null, 0),
        )
        val phone = PhoneMedia.Players(listOf(player("playing-phone", true), player("paused-phone", false)), 0)
        val entries = mediaEntries(pc, phone, mapOf("pc" to null))
        assertEquals(
            listOf("playing-pc", "playing-phone", "paused-pc", "paused-phone"),
            entries.map { it.player.id },
        )
        assertEquals(listOf("pc/pc/playing-pc", "phone/playing-phone"), entries.take(2).map { it.key })
    }

    @Test
    fun twoPlayersWithOneIdFromAPcGetDistinctKeys() {
        // A 0.1.6 Windows PC sends every window of one player with the same id (#907, #918).
        val pc = listOf(
            PcMedia.Player("pc", "Desk", player("vlc", false), null, 0),
            PcMedia.Player("pc", "Desk", player("vlc", true), null, 0),
            PcMedia.Player("pc", "Desk", player("vlc#2", false), null, 0),
        )
        val phone = PhoneMedia.Players(listOf(player("vlc", false)), 0)
        val entries = mediaEntries(pc, phone, mapOf("pc" to null))
        assertEquals(entries.size, entries.map { it.key }.toSet().size)
        assertEquals(setOf("pc/pc/vlc", "pc/pc/vlc#2", "pc/pc/vlc#2#2", "phone/vlc"), entries.map { it.key }.toSet())
        // Commands still name the player as the PC knows it.
        assertEquals(listOf("vlc", "vlc", "vlc", "vlc#2"), entries.map { it.player.id }.sorted())
    }

    @Test
    fun aKeyStaysWithItsPlayerWhenThePlayingOrderFlips() {
        fun keysByTitle(firstPlaying: Boolean): Map<String, String> {
            val pc = listOf(
                PcMedia.Player("pc", "Desk", player("vlc", firstPlaying).copy(title = "first"), null, 0),
                PcMedia.Player("pc", "Desk", player("vlc", !firstPlaying).copy(title = "second"), null, 0),
            )
            return mediaEntries(pc, PhoneMedia.Players(emptyList(), 0), emptyMap()).associate { it.player.title!! to it.key }
        }
        val before = keysByTitle(firstPlaying = true)
        val after = keysByTitle(firstPlaying = false)
        assertEquals(mapOf("first" to "pc/pc/vlc", "second" to "pc/pc/vlc#2"), before)
        assertEquals(before, after)
    }

    @Test
    fun nothingPlayingIsNothingToShow() {
        assertEquals(emptyList<MediaEntry>(), mediaEntries(emptyList(), PhoneMedia.Players(emptyList(), 0), emptyMap()))
    }

    @Test
    fun volumeAndDeviceBroadcastFilterMatchesOnlyMusicStreamOrMissingStream() {
        assertTrue(isMusicVolumeOrDeviceChange(ACTION_VOLUME_CHANGED, AudioManager.STREAM_MUSIC))
        assertTrue(isMusicVolumeOrDeviceChange(ACTION_VOLUME_CHANGED, -1))
        assertFalse(isMusicVolumeOrDeviceChange(ACTION_VOLUME_CHANGED, AudioManager.STREAM_RING))

        assertTrue(isMusicVolumeOrDeviceChange(ACTION_STREAM_DEVICES_CHANGED, AudioManager.STREAM_MUSIC))
        assertTrue(isMusicVolumeOrDeviceChange(ACTION_STREAM_DEVICES_CHANGED, -1))
        assertFalse(isMusicVolumeOrDeviceChange(ACTION_STREAM_DEVICES_CHANGED, AudioManager.STREAM_RING))

        assertFalse(isMusicVolumeOrDeviceChange("android.intent.action.OTHER", AudioManager.STREAM_MUSIC))
        assertFalse(isMusicVolumeOrDeviceChange(null, AudioManager.STREAM_MUSIC))
    }

    @Test
    fun the_output_switcher_is_for_the_app_that_plays() {
        assertEquals("com.spotify.music", playerPackage("com.spotify.music"))
        // A second session of the same app.
        assertEquals("com.spotify.music", playerPackage("com.spotify.music#2"))
    }
}
