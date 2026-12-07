// SPDX-License-Identifier: GPL-3.0-or-later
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
