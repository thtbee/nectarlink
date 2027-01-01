// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.app.ActivityManager
import android.app.Application
import android.app.ApplicationExitInfo
import android.content.Context
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowActivityManager.ApplicationExitInfoBuilder

/** The Stop button in Android's list of active apps keeps NectarLink off until the user is back. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class AndroidStopTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val stop = "fully stop ${context.packageName}/0 by user request"

    /** The app's process ended at [at]; a later call is a newer exit. */
    private fun ended(at: Long, reason: Int, description: String?, process: String = context.packageName) {
        shadowOf(context.getSystemService(ActivityManager::class.java)).addApplicationExitInfo(
            ApplicationExitInfoBuilder.newBuilder()
                .setProcessName(process)
                .setTimestamp(at)
                .setReason(reason)
                .setDescription(description)
                .build(),
        )
    }

    @Test
    fun `only the Stop button counts, on Android 13 and on later ones`() {
        val asked = ApplicationExitInfo.REASON_USER_REQUESTED
        assertTrue(AndroidStop.isStop(asked, "fully stop app.nectarlink/0 by user request"))
        assertTrue(AndroidStop.isStop(asked, "[STOP APP] fully stop app.nectarlink/0 by user request"))
        // A swipe from Recents, Force stop, and an exit that doesn't say.
        assertFalse(AndroidStop.isStop(asked, "[REMOVE TASK] remove task"))
        assertFalse(AndroidStop.isStop(asked, "remove task"))
        assertFalse(AndroidStop.isStop(asked, "[FORCE STOP] stop app.nectarlink due to from pid 1234"))
        assertFalse(AndroidStop.isStop(asked, ""))
        assertFalse(AndroidStop.isStop(asked, null))
        assertFalse(AndroidStop.isStop(ApplicationExitInfo.REASON_OTHER, stop))
    }

    @Test
    fun `after Stop nothing starts it by itself, and opening it does, once and for all`() {
        ended(1_000, ApplicationExitInfo.REASON_USER_REQUESTED, stop)
        AndroidStop.noteAtStart(context)
        assertTrue(Preferences.isStoppedByAndroid(context))
        assertTrue(Preferences.isAppQuit(context))
        assertFalse(Preferences.canReconnectInBackground(context))

        // Opened again (resumeAfterQuit). The same exit is still the newest at the next look.
        Preferences.setAppQuit(context, false)
        AndroidStop.noteAtStart(context)
        assertFalse(Preferences.isAppQuit(context))
        assertFalse(Preferences.isStoppedByAndroid(context))
    }

    @Test
    fun `closed by the phone since then, it comes back`() {
        ended(1_000, ApplicationExitInfo.REASON_USER_REQUESTED, stop)
        ended(2_000, ApplicationExitInfo.REASON_SIGNALED, null)
        AndroidStop.noteAtStart(context)
        assertFalse(Preferences.isAppQuit(context))
    }

    @Test
    fun `Quit in the app stays Quit, which a widget doesn't undo`() {
        Preferences.setAppQuit(context, true)
        ended(1_000, ApplicationExitInfo.REASON_USER_REQUESTED, stop)
        AndroidStop.noteAtStart(context)
        assertTrue(Preferences.isAppQuit(context))
        assertFalse(Preferences.isStoppedByAndroid(context))
    }

    @Test
    fun `Stop counts also when Android notes it after the new process started`() = runBlocking {
        ended(1_000, ApplicationExitInfo.REASON_SIGNALED, null)
        val before = AndroidStop.noteAtStart(context)
        assertEquals(1_000L, before)
        assertFalse(AndroidStop.notedLater(context, before, listOf(0L)) { false })
        ended(2_000, ApplicationExitInfo.REASON_USER_REQUESTED, stop)
        assertTrue(AndroidStop.notedLater(context, before, listOf(0L)) { false })
        assertTrue(Preferences.isStoppedByAndroid(context))
    }

    @Test
    fun `a late note doesn't close what the user opened meanwhile`() = runBlocking {
        val before = AndroidStop.noteAtStart(context)
        ended(2_000, ApplicationExitInfo.REASON_USER_REQUESTED, stop)
        assertFalse(AndroidStop.notedLater(context, before, listOf(0L)) { true })
        assertFalse(Preferences.isAppQuit(context))
    }

    @Test
    fun `the phone closing it isn't a Stop later either`() = runBlocking {
        ended(1_000, ApplicationExitInfo.REASON_USER_REQUESTED, stop)
        val before = AndroidStop.noteAtStart(context)
        Preferences.setAppQuit(context, false)
        // The Stop that was seen already doesn't count twice.
        assertFalse(AndroidStop.notedLater(context, before, listOf(0L)) { false })
        ended(2_000, ApplicationExitInfo.REASON_LOW_MEMORY, null)
        assertFalse(AndroidStop.notedLater(context, before, listOf(0L)) { false })
        assertFalse(Preferences.isAppQuit(context))
    }

    @Test
    fun `no exit at all changes nothing`() {
        AndroidStop.noteAtStart(context)
        assertFalse(Preferences.isAppQuit(context))
    }
}
