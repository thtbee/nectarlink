// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.usb

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.Binder
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.elevated.HelperCheckIn

/**
 * Answers a PC's adb probe before it opens a USB tunnel ([AdbProbe]), and takes the
 * Elevated helper's check-in as it starts ([HelperCheckIn], `helper/...`). Exported with
 * no permission because the shell's `content` command reaches it that way; the caller's
 * UID is the gate. It never starts the core: a PC asks only once the phone answered it.
 */
class AdbProbeProvider : ContentProvider() {
    override fun onCreate(): Boolean = true

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor {
        if (uri.pathSegments.firstOrNull() == HelperCheckIn.PATH) {
            val checkIn = MatrixCursor(arrayOf(HelperCheckIn.COLUMN))
            if (HelperCheckIn.report(Binder.getCallingUid(), uri.pathSegments)) checkIn.addRow(arrayOf(HelperCheckIn.ACCEPTED))
            return checkIn
        }
        val cursor = MatrixCursor(arrayOf(AdbProbe.COLUMN))
        val app = context?.applicationContext as? NectarlinkApplication ?: return cursor
        val phone = AdbProbe.answer(Binder.getCallingUid(), uri.pathSegments) { pc, nonce ->
            app.core.allowUsbPairing(pc, nonce)
        }
        if (phone != null) cursor.addRow(arrayOf(phone))
        return cursor
    }

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int = 0
}
