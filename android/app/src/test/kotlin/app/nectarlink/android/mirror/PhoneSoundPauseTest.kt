// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.media.AudioManager
import android.media.session.PlaybackState
import androidx.test.core.app.ApplicationProvider
import app.nectarlink.android.ui.Preferences
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneSoundPauseTest {

    @Test
    fun `decide skips when disabled, inactive, replaced, or in a call`() {
        assertEquals(
            PhoneSoundPause.PauseAction.NONE,
            PhoneSoundPause.decide(
                enabled = false,
                hadActiveSound = true,
                replaced = false,
                inCall = false,
                hasSessionAccess = true,
                hasPlayingSession = true,
                recentCapturedSound = true,
                isMusicActive = true,
                pcSpeakerPlaying = false,
            ),
        )
        assertEquals(
            PhoneSoundPause.PauseAction.NONE,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = false,
                replaced = false,
                inCall = false,
                hasSessionAccess = true,
                hasPlayingSession = true,
                recentCapturedSound = true,
                isMusicActive = true,
                pcSpeakerPlaying = false,
            ),
        )
        assertEquals(
            PhoneSoundPause.PauseAction.NONE,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = true,
                replaced = true,
                inCall = false,
                hasSessionAccess = true,
                hasPlayingSession = true,
                recentCapturedSound = true,
                isMusicActive = true,
                pcSpeakerPlaying = false,
            ),
        )
        assertEquals(
            PhoneSoundPause.PauseAction.NONE,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = true,
                replaced = false,
                inCall = true,
                hasSessionAccess = true,
                hasPlayingSession = true,
                recentCapturedSound = true,
                isMusicActive = true,
                pcSpeakerPlaying = false,
            ),
        )
    }

    @Test
    fun `decide prefers active media sessions and falls back to audio focus only when media is playing`() {
        // Playing session with notification access pauses controllers even during a brief silent gap.
        assertEquals(
            PhoneSoundPause.PauseAction.PAUSE_SESSIONS,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = true,
                replaced = false,
                inCall = false,
                hasSessionAccess = true,
                hasPlayingSession = true,
                recentCapturedSound = false,
                isMusicActive = true,
                pcSpeakerPlaying = false,
            ),
        )
        // Notification access granted, no playing session, but sound was actively captured (e.g. game/browser).
        assertEquals(
            PhoneSoundPause.PauseAction.REQUEST_AUDIO_FOCUS,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = true,
                replaced = false,
                inCall = false,
                hasSessionAccess = true,
                hasPlayingSession = false,
                recentCapturedSound = true,
                isMusicActive = true,
                pcSpeakerPlaying = false,
            ),
        )
        // Notification access granted, no playing session, no recent captured sound: don't grab focus for idle tracks.
        assertEquals(
            PhoneSoundPause.PauseAction.NONE,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = true,
                replaced = false,
                inCall = false,
                hasSessionAccess = true,
                hasPlayingSession = false,
                recentCapturedSound = false,
                isMusicActive = true,
                pcSpeakerPlaying = false,
            ),
        )
        // Without notification access: recent captured sound or active music (when not Phone as speaker) uses focus.
        assertEquals(
            PhoneSoundPause.PauseAction.REQUEST_AUDIO_FOCUS,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = true,
                replaced = false,
                inCall = false,
                hasSessionAccess = false,
                hasPlayingSession = false,
                recentCapturedSound = false,
                isMusicActive = true,
                pcSpeakerPlaying = false,
            ),
        )
        assertEquals(
            PhoneSoundPause.PauseAction.NONE,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = true,
                replaced = false,
                inCall = false,
                hasSessionAccess = false,
                hasPlayingSession = false,
                recentCapturedSound = false,
                isMusicActive = true,
                pcSpeakerPlaying = true,
            ),
        )
        assertEquals(
            PhoneSoundPause.PauseAction.NONE,
            PhoneSoundPause.decide(
                enabled = true,
                hadActiveSound = true,
                replaced = false,
                inCall = false,
                hasSessionAccess = false,
                hasPlayingSession = false,
                recentCapturedSound = false,
                isMusicActive = false,
                pcSpeakerPlaying = false,
            ),
        )
    }

    @Test
    fun `session filter targets only local playing sessions outside NectarLink`() {
        val own = "app.nectarlink"
        assertTrue(
            PhoneSoundPause.shouldPauseSession(
                PhoneSoundPause.SessionInfo("com.spotify.music", PlaybackState.STATE_PLAYING, PlaybackState.ACTION_PAUSE, isRemote = false),
                own,
            ),
        )
        assertTrue(
            PhoneSoundPause.shouldPauseSession(
                PhoneSoundPause.SessionInfo("com.google.android.youtube", PlaybackState.STATE_BUFFERING, PlaybackState.ACTION_PAUSE, isRemote = false),
                own,
            ),
        )
        assertFalse(
            "paused sessions are left alone",
            PhoneSoundPause.shouldPauseSession(
                PhoneSoundPause.SessionInfo("com.spotify.music", PlaybackState.STATE_PAUSED, PlaybackState.ACTION_PLAY, isRemote = false),
                own,
            ),
        )
        assertFalse(
            "NectarLink's own media sessions are skipped",
            PhoneSoundPause.shouldPauseSession(
                PhoneSoundPause.SessionInfo(own, PlaybackState.STATE_PLAYING, PlaybackState.ACTION_PAUSE, isRemote = false),
                own,
            ),
        )
        assertFalse(
            "remote cast sessions are skipped",
            PhoneSoundPause.shouldPauseSession(
                PhoneSoundPause.SessionInfo("com.spotify.music", PlaybackState.STATE_PLAYING, PlaybackState.ACTION_PAUSE, isRemote = true),
                own,
            ),
        )
    }

    @Test
    fun `commandFor picks stop only when a player advertises stop without pause`() {
        assertEquals(PhoneSoundPause.PauseCommand.PAUSE, PhoneSoundPause.commandFor(PlaybackState.ACTION_PAUSE))
        assertEquals(PhoneSoundPause.PauseCommand.PAUSE, PhoneSoundPause.commandFor(PlaybackState.ACTION_PLAY_PAUSE))
        assertEquals(
            PhoneSoundPause.PauseCommand.PAUSE,
            PhoneSoundPause.commandFor(PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_STOP),
        )
        assertEquals(PhoneSoundPause.PauseCommand.PAUSE, PhoneSoundPause.commandFor(0L))
        assertEquals(PhoneSoundPause.PauseCommand.STOP, PhoneSoundPause.commandFor(PlaybackState.ACTION_STOP))
    }

    @Test
    fun `hadRecentSound matches only sound heard within the recency window`() {
        assertFalse(PhoneSoundPause.hadRecentSound(0L, 10_000L))
        assertTrue(PhoneSoundPause.hadRecentSound(10_000L, 10_000L))
        assertTrue(PhoneSoundPause.hadRecentSound(10_000L, 10_000L + PhoneSoundPause.RECENT_SOUND_MS))
        assertFalse(PhoneSoundPause.hadRecentSound(10_000L, 10_000L + PhoneSoundPause.RECENT_SOUND_MS + 1L))
        assertFalse(PhoneSoundPause.hadRecentSound(10_000L, 9_999L))
    }

    @Test
    fun `call audio modes are never paused`() {
        assertFalse(PhoneSoundPause.isCallAudioMode(AudioManager.MODE_NORMAL))
        assertTrue(PhoneSoundPause.isCallAudioMode(AudioManager.MODE_RINGTONE))
        assertTrue(PhoneSoundPause.isCallAudioMode(AudioManager.MODE_IN_CALL))
        assertTrue(PhoneSoundPause.isCallAudioMode(AudioManager.MODE_IN_COMMUNICATION))
        assertTrue(PhoneSoundPause.isCallAudioMode(AudioManager.MODE_CALL_SCREENING))
        assertTrue(PhoneSoundPause.isCallAudioMode(AudioManager.MODE_CALL_REDIRECT))
        assertTrue(PhoneSoundPause.isCallAudioMode(AudioManager.MODE_COMMUNICATION_REDIRECT))
    }

    @Test
    fun `onSoundStopped defaults on and uses permanent audio focus fallback when media is active`() {
        val context = ApplicationProvider.getApplicationContext<Application>()
        assertTrue(Preferences.isPauseMediaOnPcSoundStopEnabled(context))

        val audio = context.getSystemService(AudioManager::class.java)
        val shadowAudio = shadowOf(audio)
        audio.mode = AudioManager.MODE_NORMAL
        shadowAudio.setIsMusicActive(true)
        shadowAudio.setNextFocusRequestResponse(AudioManager.AUDIOFOCUS_REQUEST_GRANTED)

        val paused = PhoneSoundPause.onSoundStopped(
            context = context,
            hadActiveSound = true,
            lastSoundAtMs = 5_000L,
            replaced = false,
            pcSpeakerPlaying = false,
            nowMs = 5_500L,
        )

        assertTrue(paused)
        val focusRequest = shadowAudio.lastAudioFocusRequest
        assertNotNull(focusRequest)
        assertEquals(AudioManager.AUDIOFOCUS_GAIN, focusRequest.audioFocusRequest.focusGain)
        assertEquals(focusRequest.audioFocusRequest, shadowAudio.lastAbandonedAudioFocusRequest)
    }

    @Test
    fun `onSoundStopped respects setting off, call modes, and silence`() {
        val context = ApplicationProvider.getApplicationContext<Application>()
        val audio = context.getSystemService(AudioManager::class.java)
        val shadowAudio = shadowOf(audio)
        shadowAudio.setNextFocusRequestResponse(AudioManager.AUDIOFOCUS_REQUEST_GRANTED)

        // During a call: never pauses.
        audio.mode = AudioManager.MODE_IN_COMMUNICATION
        shadowAudio.setIsMusicActive(true)
        assertFalse(
            PhoneSoundPause.onSoundStopped(
                context = context,
                hadActiveSound = true,
                lastSoundAtMs = 5_000L,
                replaced = false,
                pcSpeakerPlaying = false,
                nowMs = 5_100L,
            ),
        )
        assertEquals(null, shadowAudio.lastAudioFocusRequest)

        // Nothing playing: never pauses.
        audio.mode = AudioManager.MODE_NORMAL
        shadowAudio.setIsMusicActive(false)
        assertFalse(
            PhoneSoundPause.onSoundStopped(
                context = context,
                hadActiveSound = true,
                lastSoundAtMs = 0L,
                replaced = false,
                pcSpeakerPlaying = false,
                nowMs = 5_100L,
            ),
        )
        assertEquals(null, shadowAudio.lastAudioFocusRequest)

        // User turned the setting off: never pauses.
        val prefs = Preferences(context)
        prefs.updatePauseMediaOnPcSoundStop(false)
        assertFalse(Preferences.isPauseMediaOnPcSoundStopEnabled(context))
        shadowAudio.setIsMusicActive(true)
        assertFalse(
            PhoneSoundPause.onSoundStopped(
                context = context,
                hadActiveSound = true,
                lastSoundAtMs = 5_000L,
                replaced = false,
                pcSpeakerPlaying = false,
                nowMs = 5_100L,
            ),
        )
        assertEquals(null, shadowAudio.lastAudioFocusRequest)
    }

    @Test
    fun `EndPauseGate holds unmute while pause is in flight and records final outcome`() {
        val gate = PhoneSoundPause.EndPauseGate()
        assertFalse(gate.shouldDelayUnmute)

        val calls = AtomicInteger(0)
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val firstResult = AtomicBoolean(false)
        val worker = Thread {
            firstResult.set(
                gate.runOnce {
                    calls.incrementAndGet()
                    entered.countDown()
                    assertTrue(release.await(5, TimeUnit.SECONDS))
                    true
                },
            )
        }
        worker.start()
        assertTrue(entered.await(5, TimeUnit.SECONDS))

        // Main thread arrives while capture thread is still running Binder pause IPC.
        assertTrue(gate.shouldDelayUnmute)
        val secondCallerSawDelay = gate.runOnce {
            calls.incrementAndGet()
            false
        }
        assertTrue("concurrent caller must keep the unmute delay while pause is running", secondCallerSawDelay)

        release.countDown()
        worker.join(5_000)
        assertFalse(worker.isAlive)
        assertEquals(1, calls.get())
        assertTrue(firstResult.get())
        assertTrue(gate.shouldDelayUnmute)
        assertTrue(gate.runOnce { calls.incrementAndGet(); false })
        assertEquals(1, calls.get())

        gate.playsAgain()
        assertTrue("a sound that went on pauses at its next end", gate.runOnce { calls.incrementAndGet(); true })
        assertEquals(2, calls.get())

        val notPausedGate = PhoneSoundPause.EndPauseGate()
        assertFalse(notPausedGate.runOnce { false })
        assertFalse(notPausedGate.shouldDelayUnmute)
        assertFalse(notPausedGate.runOnce { true })

        val failedGate = PhoneSoundPause.EndPauseGate()
        var failedCalls = 0
        try {
            failedGate.runOnce {
                failedCalls += 1
                throw IllegalStateException("boom")
            }
            fail("expected IllegalStateException")
        } catch (_: IllegalStateException) {
            // Expected.
        }
        assertEquals(1, failedCalls)
        assertFalse("a thrown pause attempt must not leave the gate stuck in RUNNING", failedGate.shouldDelayUnmute)
        assertFalse(
            "a thrown pause attempt still satisfies at-most-once",
            failedGate.runOnce {
                failedCalls += 1
                true
            },
        )
        assertEquals(1, failedCalls)
    }
}
