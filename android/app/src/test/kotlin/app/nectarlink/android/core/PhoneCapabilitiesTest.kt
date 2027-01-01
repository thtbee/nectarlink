// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** [phoneCapabilities] for phones and builds that no test runs on; [CapabilityListPinTest] has the whole lists. */
class PhoneCapabilitiesTest {
    private val nothing = PhoneAnswers(
        microphone = false,
        camera = false,
        cameraAllowed = false,
        toggles = emptyList(),
        notificationAccess = false,
        listenerAllowed = false,
        readsSensitive = false,
        photoAccess = false,
        readsPhotoPlaces = false,
        trashesPhotos = false,
        followsCalls = false,
        controlsCalls = false,
        managesCalls = false,
        readsCallLog = false,
        dials = false,
        listsCallSims = false,
        readsContacts = false,
        readsTexts = false,
        sendsTexts = false,
        listsTextSims = false,
        sendsGroupTexts = false,
        storage = emptyList(),
        unlocksPcs = false,
        checksFinger = false,
        wantsBeacon = false,
        assistRunning = false,
        sharesAppList = false,
        decodesHevc = false,
        harmony = emptyList(),
    )
    private val off = ElevatedAnswers(
        helperRunning = false,
        input = false,
        pointerFlow = false,
        pointerAtAnyEdge = false,
        multiTouch = false,
        mouse = false,
        clipboardSync = false,
        screenMirror = false,
        deviceAudio = false,
        callAudio = false,
        appCallAudio = false,
        appWindows = false,
        appProfiles = false,
        appContinue = false,
        desktop = false,
        appManage = false,
        watchesPickup = false,
    )
    private val github = PhoneBuild(play = false, backup = true, sdk = 36)
    private val play = PhoneBuild(play = true, backup = false, sdk = 36)

    @Test
    fun aHelperChangesTextsOnlyOutsideThePlayBuild() {
        val phone = nothing.copy(readsTexts = true)
        val helper = off.copy(helperRunning = true)
        val writes = listOf(CapabilityIds.SMS_MARK_READ, CapabilityIds.SMS_MARK_UNREAD, CapabilityIds.SMS_DELETE)
        assertTrue(phoneCapabilities(phone, helper, github).containsAll(writes))
        assertEquals(emptyList<String>(), phoneCapabilities(phone, helper, play).filter { it in writes })
        // The messaging app's own button does it in both.
        val listens = phone.copy(listenerAllowed = true)
        assertEquals(listOf(CapabilityIds.SMS_MARK_READ), phoneCapabilities(listens, off, play).filter { it in writes })
    }

    @Test
    fun aPhoneBeforeAndroid10SharesItsSoundOnlyWithElevated() {
        val old = github.copy(sdk = 28)
        val sound = listOf(CapabilityIds.MIRROR_AUDIO_PLAYBACK, CapabilityIds.MIRROR_SOUND, CapabilityIds.MIRROR_VOLUME)
        assertEquals(emptyList<String>(), phoneCapabilities(nothing, off, old).filter { it in sound })
        assertEquals(sound, phoneCapabilities(nothing, off.copy(deviceAudio = true), old).filter { it in sound })
    }

    @Test
    fun assistLocksThePhoneFromAndroid9() {
        val assist = nothing.copy(assistRunning = true)
        assertFalse(CapabilityIds.MIRROR_LOCK in phoneCapabilities(assist, off, github.copy(sdk = 27)))
        assertTrue(CapabilityIds.MIRROR_LOCK in phoneCapabilities(assist, off, github.copy(sdk = 28)))
    }

    @Test
    fun whatNeedsAnAppWindowIsNotOfferedWithoutOne() {
        val extras = off.copy(appProfiles = true, appContinue = true, desktop = true)
        val offered = listOf(CapabilityIds.MIRROR_APP_PROFILES, CapabilityIds.MIRROR_APP_CONTINUE, CapabilityIds.MIRROR_DESKTOP)
        assertEquals(emptyList<String>(), phoneCapabilities(nothing, extras, github).filter { it in offered })
        assertEquals(offered, phoneCapabilities(nothing, extras.copy(appWindows = true), github).filter { it in offered })
    }
}
