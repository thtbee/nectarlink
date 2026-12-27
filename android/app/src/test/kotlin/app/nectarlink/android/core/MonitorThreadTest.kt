// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import android.content.Context
import android.content.Intent
import android.os.BatteryManager
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import app.nectarlink.android.media.ACTION_VOLUME_CHANGED
import app.nectarlink.android.toggles.PhoneToggles
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/**
 * What the phone's monitors ask the system after a change is asked on the thread Core gives
 * them, never on the main one, where a slow answer stops the app responding (#1528).
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class MonitorThreadTest {
    private val app = RuntimeEnvironment.getApplication()
    private val thread = HandlerThread("monitors-test").apply { start() }
    private val handler = Handler(thread.looper)
    private val toldOn = CopyOnWriteArrayList<Looper?>()

    @After
    fun quit() {
        thread.quitSafely()
    }

    private fun settle() {
        shadowOf(Looper.getMainLooper()).idle()
        shadowOf(thread.looper).idle()
    }

    private fun toldOnlyOnTheirThread() {
        assertTrue("nothing was told", toldOn.isNotEmpty())
        assertEquals(setOf<Looper?>(thread.looper), toldOn.toSet())
    }

    @Test
    fun `a battery change is read on the monitors' thread`() {
        val monitor = BatteryMonitor(app, handler) { toldOn += Looper.myLooper() }
        handler.post { monitor.start() }
        settle()
        app.sendBroadcast(
            Intent(Intent.ACTION_BATTERY_CHANGED)
                .setPackage(app.packageName)
                .putExtra(BatteryManager.EXTRA_LEVEL, 41)
                .putExtra(BatteryManager.EXTRA_SCALE, 100),
        )
        settle()
        handler.post { monitor.stop() }
        settle()
        toldOnlyOnTheirThread()
    }

    @Test
    fun `a setting that may change the colours is looked at on the monitors' thread`() {
        val monitor = AccentMonitor(app, handler) { toldOn += Looper.myLooper() }
        handler.post { monitor.start() }
        settle()
        toldOn.clear()
        // On the main thread, as the app's own settings are changed and told.
        app.getSharedPreferences("appearance", Context.MODE_PRIVATE).edit()
            .putBoolean("dynamic_color", false).putString("seed", "ocean").commit()
        settle()
        handler.post { monitor.stop() }
        settle()
        toldOnlyOnTheirThread()
    }

    @Test
    fun `a volume change is read on the monitors' thread`() {
        val toggles = PhoneToggles(app, handler, onChanged = { toldOn += Looper.myLooper() }, onCapabilitiesChanged = {})
        handler.post { toggles.start() }
        settle()
        toldOn.clear()
        val audio = app.getSystemService(android.media.AudioManager::class.java)
        val now = audio.getStreamVolume(android.media.AudioManager.STREAM_MUSIC)
        audio.setStreamVolume(android.media.AudioManager.STREAM_MUSIC, if (now == 5) 9 else 5, 0)
        app.sendBroadcast(Intent(ACTION_VOLUME_CHANGED).setPackage(app.packageName))
        settle()
        // Changes come in bursts, so they're read a moment after the first.
        shadowOf(thread.looper).idleFor(java.time.Duration.ofSeconds(1))
        handler.post { toggles.stop() }
        settle()
        toldOnlyOnTheirThread()
    }
}
