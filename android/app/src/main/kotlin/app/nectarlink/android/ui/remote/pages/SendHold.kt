// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import app.nectarlink.android.core.Core

/**
 * Says what's down on the PC [pcId] now. [HeldKeys] calls it only for one that offers `input.hold` ([PcAbilities.HOLDS]).
 * [onRefused] hears when the PC doesn't take it. Only that: the core doesn't wait for the answer, so "allowed" says nothing.
 */
internal fun sendHold(core: Core, pcId: String, held: Held, onRefused: (Core.RemoteAccess) -> Unit) =
    core.remoteHold(pcId, held.keys, held.buttons) { access ->
        if (access == Core.RemoteAccess.Denied || access == Core.RemoteAccess.Unsupported) onRefused(access)
    }
