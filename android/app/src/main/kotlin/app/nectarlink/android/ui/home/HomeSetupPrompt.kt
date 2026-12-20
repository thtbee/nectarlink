// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.content.Context
import app.nectarlink.android.core.CoreState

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
    fun missing(access: HomeAccessSlice, appsShared: Boolean = true): Set<String> = buildSet {
        if (!appsShared) add(APPS)
        if (!access.backgroundUnrestricted) add(BACKGROUND)
        if (!access.notificationAccess) add(NOTIFICATIONS)
        if (!access.clipboardSync) add(CLIPBOARD)
        // Nothing to turn on where the system won't run Assist (#541).
        if (!access.inputAccess && !access.assistBlocked && !access.inputInjection) {
            add(CONTROL)
        }
        if (!access.smsAccess) add(SMS)
        if (!access.callAccess) add(CALLS)
        if (!access.contactsAccess) add(CONTACTS)
        if (!access.photoAccess) add(PHOTOS)
    }

    /** [missing] for the core's whole state. */
    fun missing(state: CoreState, appsShared: Boolean = true): Set<String> =
        missing(homeAccessSlice(state), appsShared)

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
