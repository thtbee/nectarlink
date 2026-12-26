// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.media.AudioDeviceInfo
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MirrorServicePowerTest {
    @Test
    fun `the phone sound alone keeps the phone on the network`() {
        assertTrue(MirrorService.streaming(screen = false, elevatedScreen = false, sound = true))
    }

    @Test
    fun `a screen stream keeps the phone on the network with or without sound`() {
        assertTrue(MirrorService.streaming(screen = true, elevatedScreen = false, sound = false))
        assertTrue(MirrorService.streaming(screen = false, elevatedScreen = true, sound = false))
        assertTrue(MirrorService.streaming(screen = true, elevatedScreen = false, sound = true))
    }

    @Test
    fun `nothing streaming lets the phone rest`() {
        assertFalse(MirrorService.streaming(screen = false, elevatedScreen = false, sound = false))
    }

    @Test
    fun `turn phone screen off darkens a screen capture below android 15`() {
        // #1298: a Moto G8 Power on Android 11 mirrors by screen capture. Elevated turns its
        // panel off by power mode alone, which leaves the display drawing, as 0.1.5 did.
        assertFalse(MirrorService.captureNeedsPanelOn(30))
        assertTrue(MirrorService.panelOff(screenOff = true, helperDisplay = false, capturing = true, sdk = 30))
        assertTrue(MirrorService.panelOff(screenOff = true, helperDisplay = false, capturing = true, sdk = 34))
    }

    @Test
    fun `from android 15 a screen capture keeps the panel on`() {
        // There the helper can fall back to turning the whole display off, which froze a
        // screen-capture mirror on its last frame (#520).
        assertTrue(MirrorService.captureNeedsPanelOn(35))
        assertFalse(MirrorService.panelOff(screenOff = true, helperDisplay = false, capturing = true, sdk = 35))
        assertFalse(MirrorService.panelOff(screenOff = true, helperDisplay = false, capturing = true, sdk = 37))
    }

    @Test
    fun `the helpers own display goes dark on every release, and only when asked`() {
        assertTrue(MirrorService.panelOff(screenOff = true, helperDisplay = true, capturing = false, sdk = 30))
        assertTrue(MirrorService.panelOff(screenOff = true, helperDisplay = true, capturing = false, sdk = 37))
        assertFalse(MirrorService.panelOff(screenOff = false, helperDisplay = true, capturing = false, sdk = 30))
        assertFalse(MirrorService.panelOff(screenOff = false, helperDisplay = false, capturing = true, sdk = 30))
        // Nothing on screen streams yet (sound alone, or still starting).
        assertFalse(MirrorService.panelOff(screenOff = true, helperDisplay = false, capturing = false, sdk = 30))
    }

    @Test
    fun `phone sound on this pc keeps quieting playback capture`() {
        assertTrue(
            MirrorService.shouldQuietPhone(
                soundOnly = true,
                soundActive = true,
                usesPlaybackCapture = true,
                speakerOutput = false,
            ),
        )
        assertFalse(
            MirrorService.shouldQuietPhone(
                soundOnly = true,
                soundActive = true,
                usesPlaybackCapture = false,
                speakerOutput = true,
            ),
        )
        assertFalse(
            MirrorService.shouldQuietPhone(
                soundOnly = true,
                soundActive = false,
                usesPlaybackCapture = true,
                speakerOutput = true,
            ),
        )
    }

    @Test
    fun `mirror sound quiets playback capture only when media would play on the speaker`() {
        assertTrue(
            MirrorService.shouldQuietPhone(
                soundOnly = false,
                soundActive = true,
                usesPlaybackCapture = true,
                speakerOutput = true,
            ),
        )
        assertFalse(
            MirrorService.shouldQuietPhone(
                soundOnly = false,
                soundActive = true,
                usesPlaybackCapture = true,
                speakerOutput = false,
            ),
        )
        assertFalse(
            MirrorService.shouldQuietPhone(
                soundOnly = false,
                soundActive = true,
                usesPlaybackCapture = false,
                speakerOutput = true,
            ),
        )
        assertFalse(
            MirrorService.shouldQuietPhone(
                soundOnly = false,
                soundActive = false,
                usesPlaybackCapture = true,
                speakerOutput = true,
            ),
        )
    }

    @Test
    fun `routed output decision above android 12 matches only built-in speaker`() {
        assertTrue(PhoneQuiet.isSpeakerFromRoutedTypes(listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)))
        assertFalse(PhoneQuiet.isSpeakerFromRoutedTypes(listOf(AudioDeviceInfo.TYPE_WIRED_HEADSET)))
        assertFalse(PhoneQuiet.isSpeakerFromRoutedTypes(listOf(AudioDeviceInfo.TYPE_WIRED_HEADPHONES)))
        assertFalse(PhoneQuiet.isSpeakerFromRoutedTypes(listOf(AudioDeviceInfo.TYPE_USB_HEADSET)))
        assertFalse(PhoneQuiet.isSpeakerFromRoutedTypes(listOf(AudioDeviceInfo.TYPE_BLUETOOTH_A2DP)))
        assertFalse(PhoneQuiet.isSpeakerFromRoutedTypes(listOf(AudioDeviceInfo.TYPE_HEARING_AID)))
        assertFalse(PhoneQuiet.isSpeakerFromRoutedTypes(listOf(AudioDeviceInfo.TYPE_BLE_HEADSET)))
        assertFalse(PhoneQuiet.isSpeakerFromRoutedTypes(listOf(AudioDeviceInfo.TYPE_BLE_SPEAKER)))
        assertFalse(
            PhoneQuiet.isSpeakerFromRoutedTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_BLUETOOTH_A2DP),
            ),
        )
        assertFalse(PhoneQuiet.isSpeakerFromRoutedTypes(emptyList()))
    }

    @Test
    fun `output device fallback below android 13 avoids quieting wired usb or bluetooth`() {
        assertTrue(PhoneQuiet.isSpeakerFromOutputTypes(listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)))
        assertTrue(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_BUILTIN_EARPIECE),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_WIRED_HEADSET),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_WIRED_HEADPHONES),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_USB_HEADSET),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_USB_DEVICE),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_USB_ACCESSORY),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_BLUETOOTH_A2DP),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_HEARING_AID),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_BLE_HEADSET),
            ),
        )
        assertFalse(
            PhoneQuiet.isSpeakerFromOutputTypes(
                listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_BLE_SPEAKER),
            ),
        )
        assertFalse(PhoneQuiet.isSpeakerFromOutputTypes(emptyList()))
    }
}
