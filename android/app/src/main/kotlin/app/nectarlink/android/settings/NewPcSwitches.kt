// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.content.Context
import android.util.Log
import androidx.core.content.edit
import app.nectarlink.android.clipboard.ClipboardPeers
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.movedIds
import app.nectarlink.android.mic.MicService
import app.nectarlink.android.mirror.MirrorAsk

/**
 * What a PC paired from now on starts with, from another phone's settings (#1709). It only
 * ever turns a switch off, or has the phone ask before it shares its screen: a PC never
 * starts with more than it would have anyway. PCs that are already paired keep theirs.
 */
internal object NewPcSwitches {
    const val PREFS = "new_pc_switches"

    /** The core's name for opening the links a device sends. */
    const val LINKS = "links"

    /** This phone's copies going to the PC by themselves ([ClipboardPeers]). */
    const val SHARE_CLIPBOARD = "clipboard_share"

    /** Asking each time before the PC gets the screen ([MirrorAsk]). */
    const val ASK_FOR_SCREEN = "ask_for_screen"

    private const val TAG = "NewPcSwitches"

    /** The PCs that were paired when this last looked: they have their switches. */
    private const val KNOWN = "known_pcs"

    /** Whether [pc] has the switch [name] on its careful side. */
    fun isTight(context: Context, pc: Device, name: String): Boolean = when (name) {
        SHARE_CLIPBOARD -> !ClipboardPeers.shares(context, pc.id)
        ASK_FOR_SCREEN -> MirrorAsk.isOn(context, pc.id)
        MicService.TOGGLE_NAME -> !pc.micEnabled
        LINKS -> !pc.linksAllowed
        else -> name in pc.accessOff
    }

    /**
     * Gives each PC in [pcs] (all that are paired) that wasn't there before its starting
     * switches, and says whether any was. A PC paired again after a reinstall kept its own:
     * [replaced] is each old ID with the one after it. One that couldn't get them all
     * gets them the next time, so stopping halfway leaves nothing out.
     */
    @Synchronized
    fun settle(
        context: Context,
        pcs: Collection<String>,
        replaced: Map<String, String>,
        turnOff: (pc: String, switch: String) -> Unit,
    ): Boolean {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val saved = prefs.getStringSet(KNOWN, null)?.toSet()
        // Without a list, this is the first look: nothing has been imported yet.
        val known = if (saved == null) pcs.toSet() else movedIds(saved, replaced) intersect pcs.toSet()
        val fresh = pcs.filter { it !in known }
        val tight = if (fresh.isEmpty()) emptyList() else tight(context)
        val settled = known.toMutableSet()
        var changed = false
        for (pc in fresh) {
            val done = runCatching {
                for (switch in tight) {
                    when (switch) {
                        SHARE_CLIPBOARD -> ClipboardPeers.setShared(context, pc, false)
                        ASK_FOR_SCREEN -> MirrorAsk.set(context, pc, true)
                        else -> turnOff(pc, switch)
                    }
                    changed = true
                }
            }.onFailure { Log.w(TAG, "a new PC didn't get its starting switches", it) }.isSuccess
            if (done) settled += pc
        }
        if (settled != saved) prefs.edit(commit = true) { putStringSet(KNOWN, settled) }
        return changed
    }

    /** The switches a new PC starts with on their careful side. */
    private fun tight(context: Context): List<String> {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        return CopiedSettings.all.mapNotNull { setting ->
            val name = (setting.place as? Place.Saved)?.takeIf { it.file == PREFS }?.name
            val open = setting.never as? Boolean
            if (name == null || open == null) null else name.takeIf { prefs.getBoolean(name, open) != open }
        }
    }
}
