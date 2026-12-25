// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.update

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.content.edit
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.diag.FollowUpSchedule
import app.nectarlink.android.diag.Reports
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The Google Play build doesn't update itself: Google Play does. This keeps the entry
 * points the rest of the app calls. [updateIfDue] runs the daily follow-up the
 * GitHub build runs with its update check (the daily count, reports waiting to
 * go, replies to them), and [checkNow] opens NectarLink's page in the Play Store
 * (`BuildConfig.STORE_PAGE`). The GitHub build's updater is in src/github.
 */
@androidx.compose.runtime.Stable
class AppUpdater(context: Context) {
    private val context = context.applicationContext
    private val prefs = context.getSharedPreferences("updates", Context.MODE_PRIVATE)

    /** Whether this build updates itself: never, Google Play does. */
    val enabled: Boolean get() = false

    /** Unused: there's no feed to see here. */
    @Volatile var onFeedSeen: ((channel: String, version: String) -> Unit)? = null

    /** A paired device heard of a newer build: Google Play brings it. */
    @Suppress("UNUSED_PARAMETER")
    fun onHint(channel: String, version: String) = Unit

    /** For the background (ConnectionService): the follow-up, when it's due ([FollowUpSchedule]). */
    suspend fun updateIfDue() {
        val now = System.currentTimeMillis()
        if (!FollowUpSchedule.due(prefs.getLong(LAST_FOLLOW_UP, 0), now)) return
        prefs.edit { putLong(LAST_FOLLOW_UP, now) }
        withContext(Dispatchers.IO) { runCatching { Reports.followUp(context) } }
    }

    /** The store updates the app: an import has no update choices for it. */
    fun settingsImported() = Unit

    fun onAppResumed() = Unit

    /** The store updates the app: no notification of ours to open. */
    fun onUpdateNotificationOpened() = Unit

    /** The first run after an update: nothing to clean up, Google Play installed it. */
    fun onUpdated() = Unit

    /** "Update" asked for (the crash card): the Play Store, where updates come from. */
    fun checkNow() {
        val page = Intent(Intent.ACTION_VIEW, Uri.parse(BuildConfig.STORE_PAGE)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        try {
            context.startActivity(page)
        } catch (_: ActivityNotFoundException) {
            // No Play Store app to open market:// with: Play's web page.
            val web = Uri.parse("https://play.google.com/store/apps/details?id=${context.packageName}")
            runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, web).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        }
    }

    private companion object {
        const val LAST_FOLLOW_UP = "lastFollowUp"
    }
}
