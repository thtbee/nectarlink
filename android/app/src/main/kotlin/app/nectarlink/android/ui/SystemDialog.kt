// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.app.AlertDialog
import android.content.Context
import android.content.res.Configuration

/**
 * A dialog in the phone's own current style, light or dark with the phone,
 * for the see-through screens that have no app theme (the share target, the
 * unlock prompt). A plain [AlertDialog.Builder] there falls back to Android's
 * oldest dialog look (#957).
 */
fun Context.systemDialog(): AlertDialog.Builder {
    val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    val theme = if (night) {
        android.R.style.Theme_DeviceDefault_Dialog_Alert
    } else {
        android.R.style.Theme_DeviceDefault_Light_Dialog_Alert
    }
    return AlertDialog.Builder(this, theme)
}
