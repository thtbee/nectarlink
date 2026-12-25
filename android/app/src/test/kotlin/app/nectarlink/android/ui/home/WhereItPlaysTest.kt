// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.PHONE_SPEAKER_OUTPUT
import app.nectarlink.core.AudioOutputDevice
import app.nectarlink.core.DeckState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WhereItPlaysTest {
    private fun deck(vararg outputs: AudioOutputDevice) = DeckState(
        playing = true,
        volume = 50u,
        muted = false,
        micMuted = null,
        outputDevices = outputs.toList(),
        togglesOn = emptyList(),
        wifi = null,
        bluetooth = null,
        locked = null,
    )

    private val speakers = AudioOutputDevice("spk", "Built-in Audio", true)
    private val headphones = AudioOutputDevice("hp", "Headphones", false)
    private val phoneSpeaker = AudioOutputDevice(PHONE_SPEAKER_OUTPUT, "Phone speaker (NectarLink)", false)

    @Test
    fun pcTargetsListHardwareOutputsAndThisPhone() {
        val targets = pcTargets(deck(speakers, headphones))
        assertEquals(listOf("Built-in Audio", "Headphones", "This phone"), targets.map { it.title })
        assertEquals(
            listOf(PlayTarget.Kind.PC_OUTPUT, PlayTarget.Kind.PC_OUTPUT, PlayTarget.Kind.PC_TO_PHONE),
            targets.map { it.kind },
        )
        assertTrue(targets[0].selected)
        assertTrue(targets[0].isDefaultBadge)
        assertFalse(targets[1].selected)
        assertFalse(targets[1].isDefaultBadge)
        assertFalse(targets[2].selected)
        assertEquals(targets.size, targets.map { it.id }.toSet().size)
    }

    @Test
    fun whileStreamingToThePhoneThisPhoneIsTicked() {
        // The PC keeps isDefault = true on its hardware output while streaming to the phone.
        val targets = pcTargets(deck(speakers, headphones, phoneSpeaker))
        // The virtual phone speaker entry must not appear as a hardware output row.
        assertEquals(listOf("Built-in Audio", "Headphones", "This phone"), targets.map { it.title })
        assertEquals(listOf(false, false, true), targets.map { it.selected })
        assertEquals(listOf(false, false, false), targets.map { it.isDefaultBadge })
    }

    @Test
    fun pcTargetsOfferThisPhoneEvenWithOneOrZeroHardwareOutputs() {
        val single = pcTargets(deck(speakers))
        assertEquals(listOf("Built-in Audio", "This phone"), single.map { it.title })
        assertTrue(single[0].selected)
        assertFalse(single[1].selected)

        val none = pcTargets(deck())
        assertEquals(listOf("This phone"), none.map { it.title })
        assertFalse(none[0].selected)
    }

    @Test
    fun pcDefaultOutputPicksMarkedDefaultOrFirstHardwareOutput() {
        assertEquals(speakers, pcDefaultOutput(deck(headphones, speakers, phoneSpeaker)))
        val unmarkedA = AudioOutputDevice("a", "HDMI", false)
        val unmarkedB = AudioOutputDevice("b", "USB DAC", false)
        assertEquals(unmarkedA, pcDefaultOutput(deck(phoneSpeaker, unmarkedA, unmarkedB)))
        assertNull(pcDefaultOutput(deck(phoneSpeaker)))
        assertNull(pcDefaultOutput(deck()))
    }

    @Test
    fun pcPlaysOnNameUsesDefaultOutputOrThisPhoneOrPcName() {
        assertEquals("Built-in Audio", pcPlaysOnName(deck(speakers, headphones), "Rufin", "this phone"))
        assertEquals("this phone", pcPlaysOnName(deck(speakers, phoneSpeaker), "Rufin", "this phone"))
        assertEquals("Rufin", pcPlaysOnName(deck(), "Rufin", "this phone"))
        val blankName = AudioOutputDevice("x", "   ", true)
        assertEquals("Rufin", pcPlaysOnName(deck(blankName), "Rufin", "this phone"))
    }

    @Test
    fun phoneTargetsListPcsThatCanPlayTheSound() {
        val pcs = listOf(
            PcSound("pc-1", "Rufin", canPlayPhoneSound = true),
            PcSound("pc-2", "Work", canPlayPhoneSound = true),
        )
        val targets = phoneTargets(pcs = pcs, soundOnPc = null, canPickOutput = true)
        assertEquals(
            listOf(
                PlayTarget.Kind.PHONE_SPEAKER,
                PlayTarget.Kind.ANDROID_OUTPUT_PICKER,
                PlayTarget.Kind.PHONE_TO_PC,
                PlayTarget.Kind.PHONE_TO_PC,
            ),
            targets.map { it.kind },
        )
        assertEquals(listOf(true, false, false, false), targets.map { it.selected })
        assertEquals(listOf(true, true, true, true), targets.map { it.enabled })
    }

    @Test
    fun aPcWithoutTheFeatureIsShownDisabled() {
        val pcs = listOf(PcSound("pc-1", "Rufin", canPlayPhoneSound = false))
        val targets = phoneTargets(
            pcs = pcs,
            soundOnPc = null,
            canPickOutput = true,
            disabledSubtitle = { "$it off" },
        )
        val pcRow = targets.last()
        assertEquals("Rufin", pcRow.title)
        assertEquals("Rufin off", pcRow.subtitle)
        assertFalse(pcRow.enabled)
        assertFalse(pcRow.selected)
    }

    @Test
    fun whileTheSoundIsOnAPcThatPcIsTicked() {
        val pcs = listOf(
            PcSound("pc-1", "Rufin", canPlayPhoneSound = true),
            PcSound("pc-2", "Work", canPlayPhoneSound = true),
        )
        val targets = phoneTargets(pcs = pcs, soundOnPc = "pc-2", canPickOutput = true)
        assertEquals(listOf(false, false, false, true), targets.map { it.selected })
    }

    @Test
    fun noOtherOutputsRowBeforeAndroid10() {
        val pcs = listOf(PcSound("pc-1", "Rufin", canPlayPhoneSound = true))
        val targets = phoneTargets(pcs = pcs, soundOnPc = null, canPickOutput = false)
        assertFalse(targets.any { it.kind == PlayTarget.Kind.ANDROID_OUTPUT_PICKER })
        assertEquals(listOf(PlayTarget.Kind.PHONE_SPEAKER, PlayTarget.Kind.PHONE_TO_PC), targets.map { it.kind })
    }

    @Test
    fun canShowPhoneWhereItPlaysHidesOnlyWhenNoSwitcherAndNoPcs() {
        val pcs = listOf(PcSound("pc-1", "Rufin", canPlayPhoneSound = false))
        assertTrue(canShowPhoneWhereItPlays(emptyList(), null, canPickOutput = true))
        assertTrue(canShowPhoneWhereItPlays(pcs, null, canPickOutput = false))
        assertTrue(canShowPhoneWhereItPlays(emptyList(), "pc-1", canPickOutput = false))
        assertFalse(canShowPhoneWhereItPlays(emptyList(), null, canPickOutput = false))
    }

    @Test
    fun pendingPcShowsWaitingSubtitleUntilActive() {
        val pcs = listOf(PcSound("pc-1", "Rufin", canPlayPhoneSound = true))
        val waiting = phoneTargets(
            pcs = pcs,
            soundOnPc = null,
            canPickOutput = false,
            pendingPcId = "pc-1",
            pcSubtitle = "Play on PC",
            waitingSubtitle = { "Waiting for $it…" },
        )
        assertEquals("Waiting for Rufin…", waiting.last().subtitle)
        assertFalse(waiting.last().selected)

        val active = phoneTargets(
            pcs = pcs,
            soundOnPc = "pc-1",
            canPickOutput = false,
            pendingPcId = "pc-1",
            pcSubtitle = "Play on PC",
            waitingSubtitle = { "Waiting for $it…" },
        )
        assertEquals("Play on PC", active.last().subtitle)
        assertTrue(active.last().selected)
    }

    @Test
    fun phonePlaysOnNameUsesActivePcOrFallback() {
        val pcs = listOf(PcSound("pc-1", "Rufin", canPlayPhoneSound = true))
        assertEquals("this phone", phonePlaysOnName(pcs, null, null, "this phone"))
        assertEquals("Rufin", phonePlaysOnName(pcs, "pc-1", null, "this phone"))
        assertEquals("Studio", phonePlaysOnName(emptyList(), "pc-2", "Studio", "this phone"))
        assertEquals("this phone", phonePlaysOnName(emptyList(), "pc-2", null, "this phone"))
    }

    @Test
    fun pickingAnotherOutputWhileStreamingToPhoneStopsSpeakerBeforeSettingOutput() {
        val streamingDeck = deck(speakers, headphones, phoneSpeaker)
        val targets = pcTargets(streamingDeck)
        val headphonesTarget = targets.first { it.deviceId == "hp" }
        assertEquals(
            listOf(PcOutputAction.StopPhoneSpeaker, PcOutputAction.SetOutput("hp")),
            pcTargetActions(streamingDeck, headphonesTarget),
        )
    }

    @Test
    fun pickingCurrentDefaultOutputWhileStreamingToPhoneOnlyStopsSpeaker() {
        val streamingDeck = deck(speakers, headphones, phoneSpeaker)
        val targets = pcTargets(streamingDeck)
        val speakersTarget = targets.first { it.deviceId == "spk" }
        assertEquals(
            listOf(PcOutputAction.StopPhoneSpeaker),
            pcTargetActions(streamingDeck, speakersTarget),
        )
    }

    @Test
    fun pickingHardwareOutputWhileNotStreamingOnlySetsOutputWhenNotAlreadyDefault() {
        val localDeck = deck(speakers, headphones)
        val targets = pcTargets(localDeck)
        assertEquals(
            emptyList<PcOutputAction>(),
            pcTargetActions(localDeck, targets.first { it.deviceId == "spk" }),
        )
        assertEquals(
            listOf(PcOutputAction.SetOutput("hp")),
            pcTargetActions(localDeck, targets.first { it.deviceId == "hp" }),
        )
    }

    @Test
    fun pickingThisPhoneStartsSpeakerOnlyWhenNotAlreadyStreaming() {
        val localDeck = deck(speakers, headphones)
        val localPhoneTarget = pcTargets(localDeck).first { it.kind == PlayTarget.Kind.PC_TO_PHONE }
        assertEquals(listOf(PcOutputAction.StartPhoneSpeaker), pcTargetActions(localDeck, localPhoneTarget))

        val streamingDeck = deck(speakers, headphones, phoneSpeaker)
        val streamingPhoneTarget = pcTargets(streamingDeck).first { it.kind == PlayTarget.Kind.PC_TO_PHONE }
        assertEquals(emptyList<PcOutputAction>(), pcTargetActions(streamingDeck, streamingPhoneTarget))
    }

    @Test
    fun phoneTargetActionsRespectActivePcAndDisabledRows() {
        val pcs = listOf(
            PcSound("pc-1", "Rufin", canPlayPhoneSound = true),
            PcSound("pc-2", "Work", canPlayPhoneSound = true),
            PcSound("pc-3", "Old", canPlayPhoneSound = false),
        )
        val targetsOnPhone = phoneTargets(pcs, soundOnPc = null, canPickOutput = true)
        val phoneRow = targetsOnPhone.first { it.kind == PlayTarget.Kind.PHONE_SPEAKER }
        val otherRow = targetsOnPhone.first { it.kind == PlayTarget.Kind.ANDROID_OUTPUT_PICKER }
        val pc1Row = targetsOnPhone.first { it.deviceId == "pc-1" }
        val pc3Row = targetsOnPhone.first { it.deviceId == "pc-3" }

        assertEquals(emptyList<PhoneOutputAction>(), phoneTargetActions(null, phoneRow))
        assertEquals(listOf(PhoneOutputAction.OpenAndroidOutputPicker), phoneTargetActions(null, otherRow))
        assertEquals(listOf(PhoneOutputAction.StartPhoneSoundOnPc("pc-1")), phoneTargetActions(null, pc1Row))
        assertEquals(emptyList<PhoneOutputAction>(), phoneTargetActions(null, pc3Row))

        // While playing on pc-1: tapping This phone stops it; tapping pc-2 stops pc-1 first then asks pc-2.
        val targetsOnPc1 = phoneTargets(pcs, soundOnPc = "pc-1", canPickOutput = true)
        assertEquals(
            listOf(PhoneOutputAction.StopPhoneSound),
            phoneTargetActions("pc-1", targetsOnPc1.first { it.kind == PlayTarget.Kind.PHONE_SPEAKER }),
        )
        assertEquals(
            emptyList<PhoneOutputAction>(),
            phoneTargetActions("pc-1", targetsOnPc1.first { it.deviceId == "pc-1" }),
        )
        assertEquals(
            listOf(PhoneOutputAction.StopPhoneSound, PhoneOutputAction.StartPhoneSoundOnPc("pc-2")),
            phoneTargetActions("pc-1", targetsOnPc1.first { it.deviceId == "pc-2" }),
        )
    }

    @Test
    fun duplicateOutputOrPcIdsStillYieldUniqueKeys() {
        val dupDeck = deck(
            AudioOutputDevice(PC_TO_PHONE_TARGET_ID, "Weird Output", false),
            speakers,
            speakers.copy(name = "Built-in Audio duplicate"),
        )
        val pcList = pcTargets(dupDeck)
        assertEquals(pcList.size, pcList.map { it.id }.toSet().size)
        assertEquals(3, pcList.size)

        val dupPcs = listOf(
            PcSound(PHONE_SPEAKER_TARGET_ID, "Weird PC", true),
            PcSound("pc-1", "Rufin", true),
            PcSound("pc-1", "Rufin dup", true),
        )
        val phoneList = phoneTargets(dupPcs, soundOnPc = null, canPickOutput = true)
        assertEquals(phoneList.size, phoneList.map { it.id }.toSet().size)
        assertEquals(4, phoneList.size)
    }
}
