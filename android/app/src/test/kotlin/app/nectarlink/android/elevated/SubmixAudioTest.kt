// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.app.Application
import android.media.AudioRecord
import android.media.MediaRecorder
import app.nectarlink.android.elevated.HelperSound.SubmixWay
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import java.io.OutputStream

/** #1550: Elevated submix capture keeps the submix full scale without pressing volume keys. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class SubmixAudioTest {
    @Test
    fun submixWaysTryFixedVolumeBeforePlainFallbacksFromAndroid12() {
        val expected = listOf(
            SubmixWay.SHELL_FIXED_VOLUME,
            SubmixWay.SHELL_SOURCE,
            SubmixWay.ATTRS_FIXED_VOLUME,
            SubmixWay.ATTRS_PLAIN,
            SubmixWay.LEGACY_SOURCE,
        )
        for (sdk in listOf(31, 35, 37)) {
            assertEquals("sdk=$sdk", expected, HelperSound.submixWays(sdk))
        }
    }

    @Test
    fun submixWaysSkipShellContextBeforeAndroid12() {
        val expected = listOf(
            SubmixWay.ATTRS_FIXED_VOLUME,
            SubmixWay.ATTRS_PLAIN,
            SubmixWay.LEGACY_SOURCE,
        )
        for (sdk in listOf(26, 29, 30)) {
            assertEquals("sdk=$sdk", expected, HelperSound.submixWays(sdk))
        }
    }

    @Test
    fun buildSubmixAttributesSetsRemoteSubmixPresetAndFixedVolumeTag() {
        val frameworkTag = AudioRecord::class.java.getField("SUBMIX_FIXED_VOLUME").get(null) as String
        assertEquals(frameworkTag, HelperSound.SUBMIX_FIXED_VOLUME_TAG)

        val fixed = HelperSound.buildSubmixAttributes(fixedVolume = true)
        val fixedPreset = fixed.javaClass.getMethod("getCapturePreset").invoke(fixed) as Int
        @Suppress("UNCHECKED_CAST")
        val fixedTags = fixed.javaClass.getMethod("getTags").invoke(fixed) as Set<String>
        assertEquals(MediaRecorder.AudioSource.REMOTE_SUBMIX, fixedPreset)
        assertTrue("fixedVolume tag must be set", HelperSound.SUBMIX_FIXED_VOLUME_TAG in fixedTags)

        val plain = HelperSound.buildSubmixAttributes(fixedVolume = false)
        val plainPreset = plain.javaClass.getMethod("getCapturePreset").invoke(plain) as Int
        @Suppress("UNCHECKED_CAST")
        val plainTags = plain.javaClass.getMethod("getTags").invoke(plain) as Set<String>
        assertEquals(MediaRecorder.AudioSource.REMOTE_SUBMIX, plainPreset)
        assertFalse("plain attributes must not set fixedVolume", HelperSound.SUBMIX_FIXED_VOLUME_TAG in plainTags)
    }

    @Test
    fun startSubmixRecorderFallsBackAndReleasesFailedStarts() {
        val tried = mutableListOf<SubmixWay>()
        val released = mutableListOf<SubmixWay>()
        var allFailed = false
        var reportedWay: SubmixWay? = null

        val started = HelperSound.startSubmixRecorder(
            ways = HelperSound.submixWays(35),
            open = { way ->
                tried += way
                when (way) {
                    SubmixWay.SHELL_FIXED_VOLUME -> null
                    else -> way
                }
            },
            start = { way ->
                if (way == SubmixWay.SHELL_SOURCE) throw IllegalStateException("startRecording denied")
            },
            release = { released += it },
            onAllFailed = { allFailed = true },
            onStarted = { reportedWay = it },
        )

        assertEquals(SubmixWay.ATTRS_FIXED_VOLUME, started)
        assertEquals("the way that recorded is the one reported", SubmixWay.ATTRS_FIXED_VOLUME, reportedWay)
        assertEquals(
            listOf(SubmixWay.SHELL_FIXED_VOLUME, SubmixWay.SHELL_SOURCE, SubmixWay.ATTRS_FIXED_VOLUME),
            tried,
        )
        assertEquals(listOf(SubmixWay.SHELL_SOURCE), released)
        assertFalse(allFailed)
    }

    @Test
    fun startSubmixRecorderReportsLastFailureWhenEveryWayFails() {
        val released = mutableListOf<SubmixWay>()
        var reported: RuntimeException? = null
        val first = IllegalStateException("shell failed")
        val last = IllegalStateException("legacy failed")

        val started = HelperSound.startSubmixRecorder(
            ways = listOf(SubmixWay.SHELL_FIXED_VOLUME, SubmixWay.LEGACY_SOURCE),
            open = { it },
            start = { way -> throw if (way == SubmixWay.SHELL_FIXED_VOLUME) first else last },
            release = { released += it },
            onAllFailed = { reported = it },
        )

        assertNull(started)
        assertEquals(listOf(SubmixWay.SHELL_FIXED_VOLUME, SubmixWay.LEGACY_SOURCE), released)
        assertEquals(last, reported)
    }

    @Test
    fun onlyWaysWithoutTheFixedVolumeTagNeedTheSubmixHeldAtFullVolume() {
        // Those record at the submix's own volume, low by default (#241); the tagged
        // ways have AudioRecord hold it at full volume itself.
        assertEquals(
            setOf(SubmixWay.SHELL_SOURCE, SubmixWay.ATTRS_PLAIN, SubmixWay.LEGACY_SOURCE),
            SubmixWay.entries.filter { !it.fixedVolume }.toSet(),
        )
    }

    @Test
    fun streamDeviceAudioDoesNotTakeInjectorOrPressVolumeUp() {
        val methods = InputServer::class.java.declaredMethods + HelperSound::class.java.declaredMethods
        assertTrue(
            "raiseSubmixVolume must not exist (injected KEYCODE_VOLUME_UP raised phone volume to 100%, #1550)",
            methods.none { it.name == "raiseSubmixVolume" },
        )
        val streamAudio = methods.single { it.name == "streamDeviceAudio" }
        assertEquals(listOf(OutputStream::class.java), streamAudio.parameterTypes.toList())
    }
}
