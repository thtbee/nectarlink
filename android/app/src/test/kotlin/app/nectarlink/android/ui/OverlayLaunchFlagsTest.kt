// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.content.Intent
import app.nectarlink.android.elevated.PairingCodeActivity
import app.nectarlink.android.mic.MicStartActivity
import app.nectarlink.android.mirror.MirrorRequests
import app.nectarlink.android.ui.desk.TaskReminderActivity
import app.nectarlink.android.widget.WidgetMenuActivity
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Translucent and standalone-task helper screens must always exclude themselves
 * from Recents when launched (#1146, #1170) so launchers like MIUI/HyperOS don't
 * leave blank ghost cards behind.
 */
class OverlayLaunchFlagsTest {
    @Test
    fun helperActivitiesExcludeFromRecents() {
        val cases = listOf(
            "MirrorConsentActivity" to MirrorRequests.CONSENT_INTENT_FLAGS,
            "MicStartActivity" to MicStartActivity.LAUNCH_FLAGS,
            "PairingCodeActivity" to PairingCodeActivity.LAUNCH_FLAGS,
            "WidgetMenuActivity" to WidgetMenuActivity.LAUNCH_FLAGS,
            "RingActivity" to RingActivity.LAUNCH_FLAGS,
            "TaskReminderActivity" to TaskReminderActivity.LAUNCH_FLAGS,
        )
        for ((name, flags) in cases) {
            assertTrue("$name must set FLAG_ACTIVITY_NEW_TASK", (flags and Intent.FLAG_ACTIVITY_NEW_TASK) != 0)
            assertTrue(
                "$name must set FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS",
                (flags and Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS) != 0,
            )
        }
    }
}
