// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import app.nectarlink.core.MediaAction
import app.nectarlink.core.MediaPlayer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

// The PC media notification is posted again only when what it shows changes
// (#1101): a PC's player reports its position as it plays, and the media
// session carries that, not a new notification.
class PcMediaNotificationLookTest {
    private fun player(
        position: ULong? = 1_000uL,
        playing: Boolean = true,
        artKey: String? = "a1",
        actions: List<MediaAction> = listOf(MediaAction.PREVIOUS, MediaAction.PAUSE, MediaAction.NEXT),
    ) = MediaPlayer(
        id = "spotify",
        app = "Spotify",
        title = "Song",
        artist = "Band",
        album = "Album",
        playing = playing,
        duration = 200_000uL,
        position = position,
        actions = actions,
        artKey = artKey,
        art = null,
    )

    private fun look(p: MediaPlayer, title: String = "Song", hasArt: Boolean = true) =
        PcMedia.NotificationLook.of("pc", p, title, "Band", hasArt)

    @Test
    fun `where it is in the song doesn't post it again`() {
        assertEquals(look(player(position = 1_000uL)), look(player(position = 61_000uL)))
        assertEquals(look(player(position = 1_000uL)), look(player(position = null)))
    }

    @Test
    fun `what it shows does`() {
        val now = look(player())
        assertNotEquals(now, look(player(), title = "Next song"))
        assertNotEquals(now, look(player(playing = false)))
        assertNotEquals(now, look(player(artKey = "a2")))
        assertNotEquals(now, look(player(), hasArt = false))
        assertNotEquals(now, look(player(actions = listOf(MediaAction.PAUSE))))
        assertNotEquals(now, PcMedia.NotificationLook.of("other-pc", player(), "Song", "Band", true))
    }

    @Test
    fun `the same buttons in another order are the same buttons`() {
        assertEquals(
            look(player(actions = listOf(MediaAction.PREVIOUS, MediaAction.NEXT))),
            look(player(actions = listOf(MediaAction.NEXT, MediaAction.PREVIOUS))),
        )
    }
}
