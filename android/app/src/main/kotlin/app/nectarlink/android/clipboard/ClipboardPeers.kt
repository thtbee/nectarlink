// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.content.Context
import androidx.core.content.edit
import app.nectarlink.android.core.movedIds
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Per device, whether this phone's clipboard goes to it by itself (#453). On for every
 * device unless the user turns it off, so the clipboard works as it always has. Only the
 * exceptions are kept. It only affects what's sent by itself: sending the clipboard by
 * hand still goes where the user picks.
 *
 * Whether a device's clipboard is taken here is the core's `clipboard_receive` device
 * toggle, and shown from there ([app.nectarlink.android.core.Device.accessOff]).
 */
object ClipboardPeers {
    private const val PREFS = "clipboard_peers"
    private const val NOT_SHARED = "not_shared"

    @Volatile private var loaded = false
    private val _notShared = MutableStateFlow(emptySet<String>())

    /** Devices this phone's copies don't go to by themselves. */
    fun notShared(context: Context): StateFlow<Set<String>> {
        load(context)
        return _notShared.asStateFlow()
    }

    fun shares(context: Context, deviceId: String): Boolean = deviceId !in notShared(context).value

    @Synchronized
    fun setShared(context: Context, deviceId: String, on: Boolean) {
        load(context)
        val next = if (on) _notShared.value - deviceId else _notShared.value + deviceId
        prefs(context).edit { putStringSet(NOT_SHARED, next) }
        _notShared.value = next
    }

    /** Forgets an unpaired device. */
    @Synchronized
    fun forget(context: Context, deviceId: String) {
        load(context)
        if (deviceId in _notShared.value) setShared(context, deviceId, true)
    }

    /**
     * A device paired again after a reinstall has a new ID: a "don't share" made for it
     * goes along, or its clipboard would be shared again. [replaced] is each old ID with
     * the one after it.
     */
    @Synchronized
    fun move(context: Context, replaced: Map<String, String>) {
        load(context)
        val next = movedIds(_notShared.value, replaced)
        if (next == _notShared.value) return
        prefs(context).edit { putStringSet(NOT_SHARED, next) }
        _notShared.value = next
    }

    @Synchronized
    private fun load(context: Context) {
        if (loaded) return
        val prefs = prefs(context)
        _notShared.value = prefs.getStringSet(NOT_SHARED, emptySet()).orEmpty().toSet()
        loaded = true
    }

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
