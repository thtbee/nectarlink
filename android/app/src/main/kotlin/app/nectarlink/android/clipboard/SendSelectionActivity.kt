// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.clipboard

import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import app.nectarlink.android.R
import app.nectarlink.android.ui.finishOverlay

/**
 * "Send to PC" in any app's text selection menu (#1237): the selected text
 * goes to the connected PCs' clipboards, like text shared to NectarLink, and a
 * toast says how it went. No screen: it closes at once, leaving the user in
 * their app. It never hands text back, so the selection stays as it was.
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
                SendActivity.sendTextNow(this, text)
            }
        }
        finishOverlay()
    }
}
