// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.content.Context
import app.nectarlink.android.core.CoreState

/**
 * Home's "Permissions & setup" card: what it lists, and whether it shows after the user
 * hid it. Hiding remembers what the card asked for at that moment; the card comes back
 * only when something it hasn't asked for before is needed. Settings › Power and permissions
 * always lists everything.
 */
internal object HomeSetupPrompt {
    const val APPS = "apps"
    const val BACKGROUND = "background"
    /** Unrestricted, and the phone still closes the app: the maker's own setting. */
    const val CLOSED = "closed"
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
        if (!access.backgroundUnrestricted) add(BACKGROUND) else if (access.closedOften) add(CLOSED)
        if (!access.notificationAccess) add(NOTIFICATIONS)
        // Syncing in the background takes Elevated: not where the system can't have it.
        if (!access.clipboardSync && access.elevatedOffered) add(CLIPBOARD)
        // Nothing to turn on where the system won't run Assist (#541).
        if (!access.inputAccess && !access.assistBlocked && !access.inputInjection) {
            add(CONTROL)
        }
        if (!access.smsAccess) add(SMS)
        if (!access.callAccess) add(CALLS)
        if (!access.contactsAccess) add(CONTACTS)
        if (!access.photoAccess) add(PHOTOS)
    }

    /**
     * The part of [missing] the user is asked for: without these the phone can't do its everyday
     * work with a PC. The rest is for features not everyone wants, and counts only once a paired
     * PC asked for it ([wanted], as `perm.ask` names them). It's what Settings goes by too
     * (`needsYou`), so the two never disagree, except on [CLOSED], which is no permission.
     */
    fun needed(missing: Set<String>, wanted: Set<String> = emptySet()): Set<String> =
        missing.filterTo(LinkedHashSet()) { it in ESSENTIAL || ASKED_AS[it] in wanted }

    private val ESSENTIAL = setOf(APPS, BACKGROUND, CLOSED, NOTIFICATIONS)

    private val ASKED_AS = mapOf(SMS to "sms", CALLS to "phone", CONTACTS to "contacts", PHOTOS to "photos")

    /** [missing] for the core's whole state. */
    fun missing(state: CoreState, appsShared: Boolean = true): Set<String> =
        missing(homeAccessSlice(state), appsShared)

    /** Whether the card shows: something is [needed] that wasn't when it was hidden. */
    fun shouldShow(needed: Set<String>, hidden: Set<String>): Boolean =
        needed.isNotEmpty() && !hidden.containsAll(needed)

    /** What to remember when the user hides the card while it asks for [needed]. */
    fun hide(needed: Set<String>, hidden: Set<String>): Set<String> = hidden + needed

    fun loadHidden(context: Context): Set<String> =
        prefs(context).getStringSet(KEY_HIDDEN, emptySet()).orEmpty().toSet()

    fun saveHidden(context: Context, hidden: Set<String>) {
        prefs(context).edit().putStringSet(KEY_HIDDEN, hidden.toSet()).apply()
    }

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(HomeLayoutRepository.PREFS_HOME, Context.MODE_PRIVATE)
}
