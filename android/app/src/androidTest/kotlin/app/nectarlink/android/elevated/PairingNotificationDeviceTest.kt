// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.app.NotificationManager
import android.os.Build
import androidx.test.filters.SdkSuppress
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertNull
import org.junit.Assume.assumeTrue
import org.junit.Test

/**
 * A failed pairing updates the notification from an IO thread. Under Do Not
 * Disturb that used to make a Toast there, which throws on Android 11 and
 * later because the thread has no Looper (#899).
 */
@SdkSuppress(minSdkVersion = Build.VERSION_CODES.R)
class PairingNotificationDeviceTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext

    private fun shell(command: String) {
        instrumentation.uiAutomation.executeShellCommand(command).close()
    }

    private fun showOffLooper(dndHint: Boolean): Throwable? {
        var thrown: Throwable? = null
        val thread = Thread {
            thrown = runCatching { PairingNotification.show(context, "x", "x", dndHint) }.exceptionOrNull()
        }
        thread.start()
        thread.join()
        // The hint is posted to the main thread: let it run.
        instrumentation.waitForIdleSync()
        return thrown
    }

    @Test
    fun showingOffTheMainThreadUnderDoNotDisturbDoesNotThrow() {
        val pkg = context.packageName
        val manager = context.getSystemService(NotificationManager::class.java)
        val hadAccess = manager.isNotificationPolicyAccessGranted
        shell("pm grant $pkg android.permission.POST_NOTIFICATIONS")
        if (!hadAccess) shell("cmd notification allow_dnd $pkg")
        // Shell commands apply asynchronously on some builds.
        repeat(20) { if (!manager.isNotificationPolicyAccessGranted) Thread.sleep(100) }
        assumeTrue("no Do Not Disturb access", manager.isNotificationPolicyAccessGranted)
        val before = manager.currentInterruptionFilter
            .takeIf { it != NotificationManager.INTERRUPTION_FILTER_UNKNOWN } ?: NotificationManager.INTERRUPTION_FILTER_ALL
        try {
            manager.setInterruptionFilter(NotificationManager.INTERRUPTION_FILTER_PRIORITY)
            repeat(20) {
                if (manager.currentInterruptionFilter != NotificationManager.INTERRUPTION_FILTER_PRIORITY) Thread.sleep(100)
            }
            assumeTrue(manager.currentInterruptionFilter == NotificationManager.INTERRUPTION_FILTER_PRIORITY)
            assertNull(showOffLooper(dndHint = true))
            assertNull(showOffLooper(dndHint = false))
        } finally {
            manager.setInterruptionFilter(before)
            PairingNotification.dismiss(context)
            if (!hadAccess) shell("cmd notification disallow_dnd $pkg")
        }
    }
}
