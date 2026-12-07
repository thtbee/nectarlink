// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * The sections of a PC's card on Home the user folded (#659), the same on
 * every PC's card and kept on this phone.
 */
internal object HomeFolds {
    private const val PREFS = "home"
    private const val KEY = "folded_sections"

    const val SCREEN = "screen"
    const val TRANSFER = "transfer"
    const val SOUND = "sound"
    const val SYSTEM = "system"

    @Volatile
    private var folded: MutableStateFlow<Set<String>>? = null

    fun state(context: Context): StateFlow<Set<String>> = flow(context).asStateFlow()

    fun toggle(context: Context, section: String) {
        val flow = flow(context)
        val next = if (section in flow.value) flow.value - section else flow.value + section
        flow.value = next
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putStringSet(KEY, next).apply()
    }

    private fun flow(context: Context): MutableStateFlow<Set<String>> =
        folded ?: synchronized(this) {
            folded ?: MutableStateFlow(
                context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                    .getStringSet(KEY, emptySet()).orEmpty().toSet(),
            ).also { folded = it }
        }
}
