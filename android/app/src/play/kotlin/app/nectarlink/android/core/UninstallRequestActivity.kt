// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.core.app.NotificationManagerCompat

/**
 * Opens Android's own uninstall dialog for an app a PC asked to uninstall, then
 * closes; no screen of its own. The Google Play build uninstalls this way
 * ([PhoneConfirm.uninstall]). Once the PC stopped waiting and said the app wasn't
 * uninstalled, it opens nothing, so an old notification can't uninstall it later.
 */
class UninstallRequestActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val pkg = intent.getStringExtra(PhoneConfirm.EXTRA_PACKAGE)
        val notification = intent.getIntExtra(PhoneConfirm.EXTRA_NOTIFICATION, 0)
        // The ask is answered here, either way.
        if (notification != 0) runCatching { NotificationManagerCompat.from(this).cancel(PhoneConfirm.TAG, notification) }
        if (pkg != null && PhoneConfirm.stillWanted(pkg)) {
            runCatching { startActivity(Intent(Intent.ACTION_DELETE, Uri.fromParts("package", pkg, null))) }
        }
        finish()
    }
}
