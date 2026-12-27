// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.content.ActivityNotFoundException
import android.content.Context
import android.util.Log
import android.widget.Toast
import androidx.activity.result.ActivityResultLauncher
import app.nectarlink.android.R

/** What a file or folder picker is asked to show when any file will do. */
internal val ANY_FILE = arrayOf("*/*")

/**
 * Opens one of Android's file or folder pickers. They're part of its own Files app, which some
 * phones come without or have turned off: starting it throws then, and closed the app. False
 * when there's none, once the user is told.
 */
internal fun <I> ActivityResultLauncher<I>.pick(context: Context, input: I): Boolean {
    try {
        launch(input)
        return true
    } catch (e: ActivityNotFoundException) {
        Log.w("FilePickers", "this phone has no file picker", e)
    } catch (e: SecurityException) {
        Log.w("FilePickers", "this phone keeps its file picker to itself", e)
    }
    Toast.makeText(context.applicationContext, R.string.no_file_picker, Toast.LENGTH_LONG).show()
    return false
}
