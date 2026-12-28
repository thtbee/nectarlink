// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import app.nectarlink.android.core.Core

/**
 * Says what's down on the PC [pcId] now. No PC offers `input.hold` ([PcAbilities.HOLDS]) before the
 * version whose core can send it, and [HeldKeys] calls this for no other: with that core it's
 * `core.remoteHold(pcId, held.keys, held.buttons)`.
 */
@Suppress("UNUSED_PARAMETER")
internal fun sendHold(core: Core, pcId: String, held: Held) = Unit
