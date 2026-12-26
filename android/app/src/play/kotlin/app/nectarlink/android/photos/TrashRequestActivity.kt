// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import androidx.activity.ComponentActivity
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationManagerCompat

/**
 * Shows Android's own "Move to trash?" for photos and videos a PC asked to
 * delete, then closes. No screen of its own. The Google Play build, which has
 * no All files access, deletes this way: the user confirms on the phone, and
 * the items stay restorable from the trash ([RecentPhotos.moveToTrash]).
 */
class TrashRequestActivity : ComponentActivity() {
    private val confirm = registerForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { finish() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Recreated (rotated) while Android's dialog is open: its answer still comes here.
        if (savedInstanceState != null) return
        // The ask is answered here: its notification has nothing left to do.
        val notification = intent.getIntExtra(app.nectarlink.android.core.PhoneConfirm.EXTRA_NOTIFICATION, 0)
        if (notification != 0) {
            runCatching { NotificationManagerCompat.from(this).cancel(app.nectarlink.android.core.PhoneConfirm.TAG, notification) }
        }
        val uris = intent.getStringArrayListExtra(EXTRA_URIS).orEmpty().map(Uri::parse)
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || uris.isEmpty()) return finish()
        runCatching {
            val request = MediaStore.createTrashRequest(contentResolver, uris, true)
            confirm.launch(IntentSenderRequest.Builder(request.intentSender).build())
        }.onFailure { finish() }
    }

    companion object {
        /** The photos' and videos' content URIs, as strings (`app.nectarlink.android.core.PhoneConfirm`). */
        const val EXTRA_URIS = "uris"
    }
}
