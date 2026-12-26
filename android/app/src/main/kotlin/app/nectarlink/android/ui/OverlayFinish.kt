// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.app.Activity

/**
 * Closes a translucent or standalone-task helper screen (#1146, #1170): removes
 * its task from Recents when it's the task's root so launchers like MIUI/HyperOS
 * don't keep a blank ghost card around, and leaves another app's task intact
 * when started inside one.
 */
internal fun Activity.finishOverlay() {
    if (isTaskRoot) finishAndRemoveTask() else finish()
}
