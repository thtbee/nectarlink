// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.junit4.createComposeRule
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.media.PhoneMedia
import app.nectarlink.android.recorder.RecorderSession
import app.nectarlink.core.Event
import app.nectarlink.core.MediaAction
import app.nectarlink.core.MediaPlayer
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/**
 * The Now playing card's slice (S-HOME): a player playing on changes it, and it alone. Home
 * reads only whether anything plays ([HomeLiveState.hasMedia]); the card reads the players.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class HomeNowPlayingTest {
    @get:Rule val compose = createComposeRule()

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

    /** A PC's song, its position last right at [atMs]: each tick of a playing player moves it on. */
    private fun pcPlaying(atMs: Long) = listOf(PcMedia.Player("pc", "Desk", player("song", true), null, atMs))

    private val noPhonePlayers = PhoneMedia.Players(emptyList(), 0L)

    @Test
    fun equalPlayersGiveEqualSlices() {
        assertEquals(
            homeNowPlayingSlice(pcPlaying(1_000), noPhonePlayers, mapOf("pc" to null)),
            homeNowPlayingSlice(pcPlaying(1_000), noPhonePlayers, mapOf("pc" to null)),
        )
    }

    @Test
    fun aTickChangesTheNowPlayingSlice() {
        assertNotEquals(
            homeNowPlayingSlice(pcPlaying(1_000), noPhonePlayers, emptyMap()),
            homeNowPlayingSlice(pcPlaying(2_000), noPhonePlayers, emptyMap()),
        )
    }

    @Test
    fun aCoreChangeOutsideTheDecksLeavesTheDeckStatesEqual() {
        val transfer = Transfer(
            id = "t",
            deviceId = "pc",
            direction = TransferDirection.INCOMING,
            names = listOf("t.txt"),
            files = 1u,
            total = 100uL,
            done = 10uL,
            status = TransferStatus.Running,
            recording = false,
            markers = emptyList(),
            openOnArrival = false,
            shareOnArrival = false,
        )
        val before = CoreState()
        val after = before.reduce(Event.Transfer(transfer))

        assertNotEquals(before, after)
        // HomeRoute keys the card's slice on these, through distinctUntilChanged: no new slice.
        assertEquals(homeDeckStates(before), homeDeckStates(after))
    }

    @Test
    fun aTickRecomposesOnlyWhatReadsThePlayers() {
        val nowPlaying = mutableStateOf(homeNowPlayingSlice(pcPlaying(1_000), noPhonePlayers, emptyMap()))
        val live = HomeLiveState(
            transfers = mutableStateOf(HomeTransfersSlice()),
            sendQueue = mutableStateOf(HomeSendQueueSlice()),
            recorder = mutableStateOf(RecorderSession()),
            nowPlaying = nowPlaying,
        )
        val counts = Counts()
        compose.setContent {
            // What HomeScreen's body reads.
            val hasMedia = live.hasMedia
            SideEffect { counts.home++ }
            Column {
                BasicText("playing: $hasMedia")
                NowPlayingProbe(live, counts)
            }
        }
        compose.waitForIdle()
        assertEquals(1, counts.home)
        assertEquals(1, counts.card)

        // Two ticks of the song playing on: the card follows, Home doesn't move.
        compose.runOnIdle { nowPlaying.value = homeNowPlayingSlice(pcPlaying(2_000), noPhonePlayers, emptyMap()) }
        compose.waitForIdle()
        compose.runOnIdle { nowPlaying.value = homeNowPlayingSlice(pcPlaying(3_000), noPhonePlayers, emptyMap()) }
        compose.waitForIdle()
        assertEquals(1, counts.home)
        assertEquals(3, counts.card)

        // Nothing plays anymore: now Home itself changes (the card may hide).
        compose.runOnIdle { nowPlaying.value = HomeNowPlayingSlice() }
        compose.waitForIdle()
        assertEquals(2, counts.home)
    }

    private class Counts {
        var home = 0
        var card = 0
    }

    /** Reads the players as HomeGrid's Now playing card does. */
    @Composable
    private fun NowPlayingProbe(live: HomeLiveState, counts: Counts) {
        val entries = live.nowPlaying.entries
        SideEffect { counts.card++ }
        BasicText("${entries.size} at ${entries.firstOrNull()?.atElapsedMs}")
    }
}
