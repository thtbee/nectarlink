// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import app.nectarlink.android.clipboard.ClipboardPeers
import app.nectarlink.android.mirror.MirrorAsk
import app.nectarlink.android.mirror.PcSoundVolume
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.home.HomeLayoutStore
import app.nectarlink.android.ui.remote.PcControlModePrefs
import app.nectarlink.android.ui.remote.ScreenControlsPrefs
import app.nectarlink.android.ui.remote.pages.PagesStore
import app.nectarlink.android.widget.Widgets

/**
 * What this phone keeps for each PC in its own settings. A PC whose NectarLink was reinstalled has
 * a new ID once it's paired again, and its things go along. A test looks for a store that's
 * neither here nor said to stay.
 */
internal object KeptForPc {
    /** Moves everything to the PCs' new IDs: [replaced] is each old one with the one after it. What the new one has stays. */
    @Synchronized
    fun move(context: Context, replaced: Map<String, String>) {
        MirrorAsk.move(context, replaced)
        ClipboardPeers.move(context, replaced)
        Preferences.moveHomeDevice(context, replaced)
        for (old in replaced.keys) {
            val new = movedId(old, replaced)
            PcControlModePrefs.move(context, old, new)
            ScreenControlsPrefs.move(context, old, new)
            PagesStore.move(context, old, new)
            HomeLayoutStore.moveDevice(context, old, new)
            PcSoundVolume.move(context, old, new)
        }
        Widgets.movePcs(context, replaced)
    }

    /**
     * Drops what was chosen for the unpaired [pcId]. "Ask before sharing my screen" and a clipboard
     * that isn't shared stay, as they only ever ask more and send less. So does a widget's PC: the
     * widget says that it's gone, and has it again when it's paired again.
     */
    @Synchronized
    fun forget(context: Context, pcId: String) {
        PcControlModePrefs.forget(context, pcId)
        ScreenControlsPrefs.forget(context, pcId)
        PagesStore.forget(context, pcId)
        HomeLayoutStore.removeDevice(context, pcId)
        PcSoundVolume.forget(context, pcId)
    }
}
