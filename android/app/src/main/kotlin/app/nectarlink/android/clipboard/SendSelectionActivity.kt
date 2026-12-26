// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import app.nectarlink.android.R
import app.nectarlink.android.ui.finishOverlay

/**
 * "Send to PC" in any app's text selection menu (#1237): the selected text
 * takes the share sheet's path, so it asks before it goes, as text shared to
 * NectarLink does. Any app in front can start this screen itself, and without
 * the question it could replace the PC's clipboard unseen. It never hands
 * text back, so the selection stays as it was.
 */
class SendSelectionActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Only on the first start: a re-created screen must not send twice.
        if (savedInstanceState == null && intent?.action == Intent.ACTION_PROCESS_TEXT) {
            val text = ShareDrops.selectedText(intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT))
            if (text == null) {
                Toast.makeText(applicationContext, R.string.clip_nothing_shared, Toast.LENGTH_SHORT).show()
            } else {
                startActivity(
                    Intent(this, SendActivity::class.java)
                        .setAction(Intent.ACTION_SEND)
                        .setType("text/plain")
                        .putExtra(Intent.EXTRA_TEXT, text),
                )
            }
        }
        finishOverlay()
    }
}
