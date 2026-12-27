// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import androidx.core.content.edit
import org.json.JSONObject

/**
 * The folder picked for received files when each transfer began (#1773): files that
 * arrive in the app's cache are copied there at the end, whatever is picked by then.
 * Written down, as a transfer goes on where it was after the app ended.
 */
internal object ReceiveStarts {
    private const val PREFS = "receive_starts"

    /** A transfer that broke off goes on for a week at most: the core keeps its files that long. */
    private const val KEPT_MS = 8L * 24 * 60 * 60 * 1000

    private fun prefs(context: Context): SharedPreferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Transfer [id] is coming in: notes the folder picked now, unless it began before. */
    fun note(context: Context, id: String, now: Long = System.currentTimeMillis()) {
        val prefs = prefs(context)
        if (prefs.contains(id)) return
        val into = ReceiveDestination.current(context)
        val json = JSONObject()
            .put("tree", into?.tree?.toString().orEmpty())
            .put("folder", into?.label.orEmpty())
            .put("at", now)
        val old = prefs.all.filterValues { now - startedAt(it) !in 0..KEPT_MS }.keys
        prefs.edit {
            old.forEach(::remove)
            putString(id, json.toString())
        }
    }

    /** The folder transfer [id] goes to, or `null` for Download/Nectarlink. One that isn't known goes to the folder picked now. */
    fun of(context: Context, id: String): ReceiveDestination.Picked? {
        val json = prefs(context).getString(id, null)?.let { runCatching { JSONObject(it) }.getOrNull() }
            ?: return ReceiveDestination.current(context)
        val tree = json.optString("tree").takeIf { it.isNotEmpty() } ?: return null
        return ReceiveDestination.Picked(Uri.parse(tree), json.optString("folder"))
    }

    /** Transfer [id] is over. */
    fun forget(context: Context, id: String) {
        prefs(context).edit { remove(id) }
    }

    private fun startedAt(value: Any?): Long =
        runCatching { JSONObject(value as String).getLong("at") }.getOrDefault(0L)
}
