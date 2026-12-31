// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.content.Context
import android.content.SharedPreferences
import android.util.Log
import androidx.core.content.edit
import app.nectarlink.android.clipboard.ClipboardPeers
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.movedIds
import app.nectarlink.android.mic.MicService
import app.nectarlink.android.mirror.MirrorAsk
import app.nectarlink.android.mirror.ScreenYes

/**
 * What a PC paired from now on starts with: the phone asks before it shares its screen, and
 * what another phone's settings brought (#1709), which only ever turns a switch off. PCs
 * that are already paired keep theirs.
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

    /** PCs that were unpaired, each with when: "id time". */
    private const val LEFT = "left_pcs"

    /** How long an unpaired PC's choice about asking for the screen is kept, should it be paired again. */
    internal const val KEEP_MS = 7 * 24 * 60 * 60 * 1000L

    /** Whether [pcId] was paired just now and hasn't its starting switches yet. */
    fun isNew(context: Context, pcId: String): Boolean {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        return prefs.getStringSet(KNOWN, null)?.contains(pcId) == false && pcId !in left(prefs, System.currentTimeMillis())
    }

    /** The PCs whose choice about the screen is kept, each with since when. */
    private fun left(prefs: SharedPreferences, now: Long): Map<String, Long> = prefs.getStringSet(LEFT, null).orEmpty()
        .associate { it.substringBefore(' ') to (it.substringAfter(' ').toLongOrNull() ?: 0L) }
        .filterValues { now - it in 0..KEEP_MS }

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
     * gets them the next time, so stopping halfway leaves nothing out. One unpaired and
     * paired again within [KEEP_MS] asks for the screen as it did before.
     */
    @Synchronized
    fun settle(
        context: Context,
        pcs: Collection<String>,
        replaced: Map<String, String>,
        now: Long = System.currentTimeMillis(),
        turnOff: (pc: String, switch: String) -> Unit,
    ): Boolean {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val saved = prefs.getStringSet(KNOWN, null)?.toSet()
        // Without a list, this is the first look: nothing has been imported yet.
        val before = if (saved == null) pcs.toSet() else movedIds(saved, replaced)
        val known = before intersect pcs.toSet()
        val savedLeft = prefs.getStringSet(LEFT, null).orEmpty().toSet()
        val left = left(prefs, now) + (before - known).associateWith { now }
        (before - known).forEach(ScreenYes::takeBack)
        val fresh = pcs.filter { it !in known }
        val tight = if (fresh.isEmpty()) emptyList() else tight(context) - ASK_FOR_SCREEN
        val settled = known.toMutableSet()
        var changed = false
        for (pc in fresh) {
            // First, so nothing that fails below leaves it out. Imported or not, a new PC asks.
            if (pc !in left) MirrorAsk.set(context, pc, true)
            val done = runCatching {
                for (switch in tight) {
                    when (switch) {
                        SHARE_CLIPBOARD -> ClipboardPeers.setShared(context, pc, false)
                        else -> turnOff(pc, switch)
                    }
                    changed = true
                }
            }.onFailure { Log.w(TAG, "a new PC didn't get its starting switches", it) }.isSuccess
            if (done) settled += pc
        }
        // One that needs another try asks already, or its user has said Always allow since.
        val again = (fresh - settled).associateWith { now }
        val nowLeft = (left - settled + again).mapTo(mutableSetOf()) { (pc, at) -> "$pc $at" }
        if (settled != saved || nowLeft != savedLeft) {
            prefs.edit(commit = true) {
                putStringSet(KNOWN, settled)
                putStringSet(LEFT, nowLeft)
            }
        }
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
