// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.core.Core
import app.nectarlink.core.Link

/** Why no controller can be plugged in over [link], or null when the PC can be asked. */
internal fun padBlockedBy(link: Link): Core.PadAccess? = when {
    link !is Link.Online -> Core.PadAccess.Offline
    link.bluetooth -> Core.PadAccess.OnlyBluetooth
    else -> null
}
