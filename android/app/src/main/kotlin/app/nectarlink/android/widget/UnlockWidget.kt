// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.core.Device

/** What a tap on the Unlock PC widget does, from the PCs and the one picked for it (#1341). */
internal sealed interface UnlockTarget {
    /** No PC is paired: open the app to pair one. */
    data object Pair : UnlockTarget

    /** Several PCs and none picked for this widget: ask which, then unlock it. */
    data object Choose : UnlockTarget

    data class Pc(val pc: Device) : UnlockTarget
}

internal object UnlockWidget {
    const val UNLOCK_FROM_PHONE = "device.unlock_from_phone"

    /** The only PC, or the one picked for this widget while it's still paired. */
    fun target(pcs: List<Device>, pickedId: String?): UnlockTarget {
        pcs.firstOrNull { it.id == pickedId }?.let { return UnlockTarget.Pc(it) }
        return when (pcs.size) {
            0 -> UnlockTarget.Pair
            1 -> UnlockTarget.Pc(pcs.single())
            else -> UnlockTarget.Choose
        }
    }

    /**
     * Why [pc] can't be asked to unlock now, as a message taking its name, or null when it
     * can. The same rules as Unlock PC in the app and the power menu: connected, unlocking
     * set up on the PC, and turned on for it on this phone. The PC then asks this phone for
     * the fingerprint, as it does from the app.
     */
    @StringRes
    fun blocked(pc: Device?): Int? = when {
        pc == null -> R.string.widget_pc_no_pc
        !pc.online -> R.string.widget_unlock_offline
        !pc.has(UNLOCK_FROM_PHONE) || !pc.unlockEnabled -> R.string.pc_unlock_off
        else -> null
    }
}
