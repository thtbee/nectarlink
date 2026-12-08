// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.content.Context
import app.nectarlink.android.core.CoreState
import app.nectarlink.services.client.NectarlinkServiceContract

/**
 * Home's "Permissions & setup" card: what it lists, and whether it shows after the user
 * hid it. Hiding remembers everything the card listed at that moment; the card comes back
 * only when something it hasn't listed before needs setting up. Settings › Power and permissions
 * always lists everything.
 */
internal object HomeSetupPrompt {
    const val APPS = "apps"
    const val BACKGROUND = "background"
    const val NOTIFICATIONS = "notifications"
    const val CLIPBOARD = "clipboard"
    const val CONTROL = "control"
    const val SMS = "sms"
    const val CALLS = "calls"
    const val CONTACTS = "contacts"
    const val PHOTOS = "photos"

    private const val KEY_HIDDEN = "setup_card_hidden"

    /**
     * What the card still lists. [appsShared]: whether paired PCs may get the installed apps
     * list (always outside the Play build, where it has its own disclosure).
     */
    fun missing(state: CoreState, appsShared: Boolean = true): Set<String> = buildSet {
        if (!appsShared) add(APPS)
        if (!state.backgroundUnrestricted) add(BACKGROUND)
        if (!state.notificationAccess) add(NOTIFICATIONS)
        if (!state.hasElevatedCapability(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC)) add(CLIPBOARD)
        // Nothing to turn on where the system won't run Assist (#541).
        if (!state.inputAccess && !state.assistBlocked &&
            !state.hasElevatedCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION)
        ) {
            add(CONTROL)
        }
        if (!state.smsAccess) add(SMS)
        if (!state.callAccess) add(CALLS)
        if (!state.contactsAccess) add(CONTACTS)
        if (!state.photoAccess) add(PHOTOS)
    }

    /** Whether the card shows: something is missing that wasn't listed when it was hidden. */
    fun shouldShow(missing: Set<String>, hidden: Set<String>): Boolean =
        missing.isNotEmpty() && !hidden.containsAll(missing)

    /** What to remember when the user hides the card while it lists [missing]. */
    fun hide(missing: Set<String>, hidden: Set<String>): Set<String> = hidden + missing

    fun loadHidden(context: Context): Set<String> =
        prefs(context).getStringSet(KEY_HIDDEN, emptySet()).orEmpty().toSet()

    fun saveHidden(context: Context, hidden: Set<String>) {
        prefs(context).edit().putStringSet(KEY_HIDDEN, hidden.toSet()).apply()
    }

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(HomeLayoutRepository.PREFS_HOME, Context.MODE_PRIVATE)
}
