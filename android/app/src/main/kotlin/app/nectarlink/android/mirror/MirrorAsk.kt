// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import androidx.core.content.edit
import app.nectarlink.android.core.movedIds
import app.nectarlink.android.settings.NewPcSwitches
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Ask before sharing the screen: PCs whose requests to see this phone's screen always
 * wait for a tap, even while Elevated could share it at once. On for a PC paired since
 * 0.1.8 until the user taps Always allow ([NewPcSwitches]); one paired before keeps what
 * it had. Only this phone's user turns it off: no PC, settings file or script can.
 */
object MirrorAsk {
    private const val PREFS = "mirror_ask"
    private const val KEY = "pcs"

    @Volatile private var loaded = false
    private val _pcs = MutableStateFlow(emptySet<String>())

    /** The PCs that ask each time. */
    fun pcs(context: Context): StateFlow<Set<String>> {
        load(context)
        return _pcs.asStateFlow()
    }

    fun isOn(context: Context, pcId: String): Boolean = pcId in pcs(context).value

    /** Whether [pcId] asks each time; also one so new that it has no switches yet. */
    fun asks(context: Context, pcId: String): Boolean = isOn(context, pcId) || NewPcSwitches.isNew(context, pcId)

    /**
     * Whether a request of [pcId] for the screen or an app window waits for a tap now: it
     * asks each time, and no yes covers it.
     */
    fun mustAsk(context: Context, pcId: String): Boolean =
        asks(context, pcId) && !ScreenYes.covers(pcId)

    @Synchronized
    fun set(context: Context, pcId: String, on: Boolean) {
        load(context)
        ScreenYes.takeBack(pcId)
        AskPause.lift(pcId)
        val next = if (on) _pcs.value + pcId else _pcs.value - pcId
        prefs(context).edit { putStringSet(KEY, next) }
        _pcs.value = next
    }

    /**
     * A PC paired again after a reinstall has a new ID: the choice made for it goes along.
     * [replaced] is each old ID with the one after it.
     */
    @Synchronized
    fun move(context: Context, replaced: Map<String, String>) {
        load(context)
        val next = movedIds(_pcs.value, replaced)
        if (next == _pcs.value) return
        prefs(context).edit { putStringSet(KEY, next) }
        _pcs.value = next
    }

    @Synchronized
    private fun load(context: Context) {
        if (loaded) return
        _pcs.value = prefs(context).getStringSet(KEY, emptySet()).orEmpty().toSet()
        loaded = true
    }

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
