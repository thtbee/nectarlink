// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.storage

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.files.pick

/**
 * Opens Android's folder picker and shares the folder picked with paired PCs,
 * then closes. No screen of its own.
 *
 * Where the GitHub build asks for All files access, the Google Play build
 * opens this instead: Play allows All files access to file managers only, and
 * picked folders already cover phone storage on the PC. So does every build on
 * Android 10, whose scoped storage leaves no All files access to ask for
 * ([PhoneStorage.allFilesAccessIntent]).
 */
class PickFolderActivity : ComponentActivity() {
    private val pick = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) (application as NectarlinkApplication).core.addSafFolder(tree)
        finish()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Recreated (rotated) while the picker is open: its answer still comes here.
        if (savedInstanceState == null) {
            if (!pick.pick(this, null)) finish()
        }
    }
}
