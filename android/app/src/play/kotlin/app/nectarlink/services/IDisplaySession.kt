// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.services

import android.os.ParcelFileDescriptor

interface IDisplaySession {
    val videoReadFd: ParcelFileDescriptor?
    fun requestKeyframe()
    fun resize(width: Int, height: Int, dpi: Int)
    fun close()
}
