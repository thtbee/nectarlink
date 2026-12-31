// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.app.AlarmManager
import android.app.Application
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.PowerManager
import app.nectarlink.android.ui.Preferences
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** The alarm that brings the connection back is there only while NectarLink may run and Android lets it. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class ComeBackTest {
    private val context: Context = RuntimeEnvironment.getApplication()

    private fun alarms() = shadowOf(context.getSystemService(AlarmManager::class.java)).scheduledAlarms

    private fun unrestricted(on: Boolean) =
        shadowOf(context.getSystemService(PowerManager::class.java)).setIgnoringBatteryOptimizations(context.packageName, on)

    @Before
    fun start() {
        Preferences.setAppQuit(context, false)
        unrestricted(true)
    }

    @Test
    fun `one alarm repeats without waking the phone`() {
        ComeBack.sync(context)
        ComeBack.sync(context)
        val alarm = alarms().single()
        assertEquals(AlarmManager.ELAPSED_REALTIME, alarm.type)
        ComeBack.cancel(context)
        assertTrue(alarms().isEmpty())
        // And it can be set again.
        ComeBack.sync(context)
        assertEquals(1, alarms().size)
    }

    @Test
    fun `after Force stop it is set again`() {
        ComeBack.sync(context)
        // The alarm goes, what it would have sent can stay, and a new process starts.
        val left = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, ComeBackReceiver::class.java),
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        )
        context.getSystemService(AlarmManager::class.java).cancel(left)
        ComeBack.setHere = false
        assertTrue(alarms().isEmpty())

        ComeBack.sync(context)
        assertEquals(1, alarms().size)
        // One that's still there is replaced, not doubled.
        ComeBack.setHere = false
        ComeBack.sync(context)
        assertEquals(1, alarms().size)
    }

    @Test
    fun `Quit and a limited battery take it away`() {
        ComeBack.sync(context)
        Preferences.setAppQuit(context, true)
        ComeBack.sync(context)
        assertTrue(alarms().isEmpty())

        Preferences.setAppQuit(context, false)
        ComeBack.sync(context)
        assertEquals(1, alarms().size)
        unrestricted(false)
        ComeBack.sync(context)
        assertTrue(alarms().isEmpty())
    }

    @Test
    fun `it needs both`() {
        assertTrue(ComeBack.wanted(mayRun = true, unrestricted = true))
        assertFalse(ComeBack.wanted(mayRun = false, unrestricted = true))
        assertFalse(ComeBack.wanted(mayRun = true, unrestricted = false))
    }
}
