// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertRangeInfoEquals
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import app.nectarlink.android.R
import app.nectarlink.android.core.PHONE_SPEAKER_OUTPUT
import app.nectarlink.core.AudioOutputDevice
import app.nectarlink.core.DeckState
import app.nectarlink.core.PcOutput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** The PC's outputs with a volume of their own (#1731). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcOutputsTest {
    @get:Rule
    val compose = createComposeRule()

    private val speakers = PcOutput("spk", "Speakers", true, 70u, false)
    private val headset = PcOutput("hs", "Headset", false, 30u, false)
    private val tv = PcOutput("tv", "TV", false, null, null)

    private fun deck(vararg outputs: AudioOutputDevice) = DeckState(
        playing = false,
        volume = 70u,
        muted = false,
        micMuted = null,
        outputDevices = outputs.toList(),
        togglesOn = emptyList(),
        wifi = null,
        bluetooth = null,
        locked = null,
    )

    private fun known(id: String, name: String, isDefault: Boolean) = AudioOutputDevice(id, name, isDefault)

    private fun text(id: Int, vararg args: Any) = RuntimeEnvironment.getApplication().getString(id, *args)

    @Test
    fun theListStaysInPlaceWhenAnotherBecomesTheDefault() {
        val before = deck(known("spk", "Speakers", true), known("hs", "Headset", false))
        val after = deck(known("hs", "Headset", true), known("spk", "Speakers", false))
        val levels = listOf(speakers, headset)
        for (listed in listOf(null, levels)) {
            assertEquals(listOf("hs", "spk"), pcListedOutputs(before, listed).map { it.id })
            assertEquals(listOf("hs", "spk"), pcListedOutputs(after, listed).map { it.id })
            assertEquals(listOf(true, false), pcListedOutputs(after, listed).map { it.isDefault })
        }
    }

    @Test
    fun aTapHereShowsBeforeThePcsListSaysSo() {
        // The state already has the headset as the default, the list not yet.
        val picked = deck(known("spk", "Speakers", false), known("hs", "Headset", true))
        assertEquals("hs", pcOutputTargets(picked, listOf(speakers, headset)).single { it.selected }.deviceId)
        // An output the state doesn't know yet: the list's own default counts.
        val other = deck(known("old", "Old", true))
        assertEquals("spk", pcOutputTargets(other, listOf(speakers, headset)).single { it.selected }.deviceId)
    }

    @Test
    fun anOlderPcsOutputsAreStillListed() {
        val deck = deck(known("spk", "Speakers", true), known("hs", "Headset", false), known(PHONE_SPEAKER_OUTPUT, "Phone", false))
        assertEquals(listOf("Headset", "Speakers"), pcOutputTargets(deck, null).map { it.title })
        assertEquals(listOf("Headset", "Speakers"), pcOutputTargets(deck, emptyList()).map { it.title })
        // The phone as the PC's speaker doesn't take the tick here: it has a switch of its own.
        assertEquals("spk", pcOutputTargets(deck, null).single { it.selected }.deviceId)
    }

    @Test
    fun aSliderSetsItsOwnOutputOnly() {
        val volumes = mutableListOf<Pair<String, Int>>()
        val mutes = mutableListOf<Pair<String, Boolean>>()
        val levels = PcOutputLevels(
            outputs = listOf(speakers, headset),
            onVolume = { output, volume -> volumes += output to volume },
            onMuted = { output, muted -> mutes += output to muted },
        )
        compose.setContent {
            MaterialTheme { PcOutputVolumeRow(output = headset, levels = levels, ink = Color.Black) }
        }
        val slider = compose.onNodeWithContentDescription(text(R.string.pc_output_volume, "Headset"))
        slider.assertRangeInfoEquals(ProgressBarRangeInfo(30f, 0f..100f, 0))
        slider.performSemanticsAction(SemanticsActions.SetProgress) { it(55f) }
        compose.onNodeWithContentDescription(text(R.string.pc_output_mute, "Headset"))
            .performClick()
        compose.runOnIdle {
            assertEquals(listOf("hs" to 55), volumes)
            assertEquals(listOf("hs" to true), mutes)
        }
    }

    @Test
    fun anOutputWithoutAVolumeHasNoSlider() {
        assertEquals(null, PcOutputLevels(listOf(speakers), { _, _ -> }, { _, _ -> }).of("tv"))
        val levels = PcOutputLevels(listOf(tv), { _, _ -> }, { _, _ -> })
        compose.setContent {
            MaterialTheme { PcOutputVolumeRow(output = tv, levels = levels, ink = Color.Black) }
        }
        compose.onNodeWithContentDescription(text(R.string.pc_output_volume, "TV")).assertDoesNotExist()
        compose.onNodeWithContentDescription(text(R.string.pc_output_mute, "TV")).assertDoesNotExist()
        assertTrue(levels.outputs.single().volume == null)
    }
}
