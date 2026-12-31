// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import app.nectarlink.android.ui.Preferences
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ConnectionServiceStartTest {
    @Test
    fun passiveUpdatesRespectTheConnectionMode() {
        assertTrue(Preferences.canReconnectInBackground(background = true, quit = false, usbOnly = false))
        assertFalse(Preferences.canReconnectInBackground(background = false, quit = false, usbOnly = false))
        assertFalse(Preferences.canReconnectInBackground(background = true, quit = true, usbOnly = false))
        assertFalse(Preferences.canReconnectInBackground(background = true, quit = false, usbOnly = true))
    }

    @Test
    fun `a service android started by itself starts once more when the app is on the screen`() {
        assertTrue(ConnectionService.startsAgain(sdk = 37, onScreen = true, startedOnScreen = false))
        // Once is enough, the background doesn't help, and older versions don't need it.
        assertFalse(ConnectionService.startsAgain(sdk = 37, onScreen = true, startedOnScreen = true))
        assertFalse(ConnectionService.startsAgain(sdk = 37, onScreen = false, startedOnScreen = false))
        assertFalse(ConnectionService.startsAgain(sdk = 36, onScreen = true, startedOnScreen = false))
    }

    @Test
    fun `foreground launch uses startService to avoid arming FGS timer`() {
        assertEquals(
            ConnectionService.StartStrategy.START_SERVICE,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = true,
                usbOnlyEnabled = false,
                usbConnected = false,
                fromForeground = true,
            ),
        )
    }

    @Test
    fun `background launch uses startForegroundService`() {
        assertEquals(
            ConnectionService.StartStrategy.START_FOREGROUND_SERVICE,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = true,
                usbOnlyEnabled = false,
                usbConnected = false,
                fromForeground = false,
            ),
        )
    }

    @Test
    fun `disabled background service skips starting`() {
        assertEquals(
            ConnectionService.StartStrategy.SKIP,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = false,
                usbOnlyEnabled = false,
                usbConnected = true,
                fromForeground = true,
            ),
        )
    }

    @Test
    fun `usb only without connected pc skips starting even in foreground`() {
        assertEquals(
            ConnectionService.StartStrategy.SKIP,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = true,
                usbOnlyEnabled = true,
                usbConnected = false,
                fromForeground = true,
            ),
        )
    }

    @Test
    fun `usb only with connected pc follows foreground vs background rule`() {
        assertEquals(
            ConnectionService.StartStrategy.START_SERVICE,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = true,
                usbOnlyEnabled = true,
                usbConnected = true,
                fromForeground = true,
            ),
        )
        assertEquals(
            ConnectionService.StartStrategy.START_FOREGROUND_SERVICE,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = true,
                usbOnlyEnabled = true,
                usbConnected = true,
                fromForeground = false,
            ),
        )
    }

    @Test
    fun `skips start when already running in foreground`() {
        assertEquals(
            ConnectionService.StartStrategy.SKIP,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = true,
                usbOnlyEnabled = false,
                usbConnected = false,
                fromForeground = false,
                alreadyRunning = true,
            ),
        )
        assertEquals(
            ConnectionService.StartStrategy.SKIP,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = true,
                usbOnlyEnabled = false,
                usbConnected = false,
                fromForeground = true,
                alreadyRunning = true,
            ),
        )
    }

    @Test
    fun `promotes before stop only when foreground start has not entered foreground`() {
        assertTrue(ConnectionService.shouldPromoteBeforeStop(requiresForeground = true, foregroundStarted = false))
        assertFalse(ConnectionService.shouldPromoteBeforeStop(requiresForeground = true, foregroundStarted = true))
        assertFalse(ConnectionService.shouldPromoteBeforeStop(requiresForeground = false, foregroundStarted = false))
        assertFalse(ConnectionService.shouldPromoteBeforeStop(requiresForeground = false, foregroundStarted = true))
    }

    @Test
    fun `usb wake counts as foreground start even without extra flag`() {
        assertTrue(
            ConnectionService.intentRequiresForeground(
                action = ConnectionService.ACTION_USB_WAKE,
                foregroundExtra = false,
            ),
        )
        assertTrue(
            ConnectionService.intentRequiresForeground(
                action = ConnectionService.ACTION_WATCHDOG_WAKE,
                foregroundExtra = false,
            ),
        )
        assertTrue(ConnectionService.intentRequiresForeground(action = null, foregroundExtra = true))
        assertFalse(ConnectionService.intentRequiresForeground(action = null, foregroundExtra = false))
    }

    @Test
    fun `a background start Android allows arms no foreground-service timer`() {
        // #1350: startForegroundService from Core.start missed its window on a vivo phone.
        var plain = 0
        var foreground = 0
        val result = ConnectionService.startFromBackground(plain = { plain++ }, foreground = { foreground++ })
        assertEquals(ConnectionService.StartStrategy.START_SERVICE, result.getOrNull())
        assertEquals(1, plain)
        assertEquals(0, foreground)
    }

    @Test
    fun `a refused background start falls back to startForegroundService`() {
        var foreground = 0
        val result = ConnectionService.startFromBackground(
            plain = { throw IllegalStateException("Not allowed to start service Intent: app is in background") },
            foreground = { foreground++ },
        )
        assertEquals(ConnectionService.StartStrategy.START_FOREGROUND_SERVICE, result.getOrNull())
        assertEquals(1, foreground)
    }

    @Test
    fun `a foreground start Android refuses too is reported, not thrown`() {
        val refused = IllegalStateException("ForegroundServiceStartNotAllowedException")
        val result = ConnectionService.startFromBackground(
            plain = { throw IllegalStateException("background") },
            foreground = { throw refused },
        )
        assertTrue(result.isFailure)
        assertEquals(refused, result.exceptionOrNull())
    }

    @Test
    fun `another failure of the plain start doesn't try a foreground start`() {
        // Only a background-start refusal changes with startForegroundService; a missing
        // permission would fail there too, and arm the timer for nothing.
        var foreground = 0
        val denied = SecurityException("not allowed")
        val result = ConnectionService.startFromBackground(plain = { throw denied }, foreground = { foreground++ })
        assertEquals(denied, result.exceptionOrNull())
        assertEquals(0, foreground)
    }

    @Test
    fun `passive background launch without fallback exemption resolves to plain start`() {
        // #1111, #1364: with battery optimization or battery saver on, passive background
        // callers must not arm Android's foreground-service timeout timer.
        assertEquals(
            ConnectionService.StartStrategy.START_SERVICE,
            ConnectionService.resolveStartStrategy(
                backgroundServiceEnabled = true,
                usbOnlyEnabled = false,
                usbConnected = false,
                fromForeground = false,
                allowForegroundFallback = false,
            ),
        )
    }

    @Test
    fun `refused background start skips startForegroundService when fallback is disallowed`() {
        var foreground = 0
        val refused = IllegalStateException("Not allowed to start service Intent: app is in background")
        val result = ConnectionService.startFromBackground(
            plain = { throw refused },
            foreground = { foreground++ },
            allowForegroundFallback = false,
        )
        assertTrue(result.isFailure)
        assertEquals(refused, result.exceptionOrNull())
        assertEquals(0, foreground)
    }
}
