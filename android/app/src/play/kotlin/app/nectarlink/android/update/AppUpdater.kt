// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.update

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import app.nectarlink.android.BuildConfig

/**
 * The Google Play and F-Droid builds don't update themselves: their store
 * does. This keeps the entry points the rest of the app calls, and they do
 * nothing, except [checkNow], which opens NectarLink's page in that store
 * (`BuildConfig.STORE_PAGE`). The GitHub build's updater is in src/github;
 * src/play and src/fdroid each have this same file.
 */
@androidx.compose.runtime.Stable
class AppUpdater(context: Context) {
    private val context = context.applicationContext

    /** Whether this build updates itself: never, its store does. */
    val enabled: Boolean get() = false

    /** Unused: there's no feed to see here. */
    @Volatile var onFeedSeen: ((channel: String, version: String) -> Unit)? = null

    /** A paired device heard of a newer build: the store brings it. */
    @Suppress("UNUSED_PARAMETER")
    fun onHint(channel: String, version: String) = Unit

    suspend fun updateIfDue() = Unit

    fun onAppResumed() = Unit

    /** The first run after an update: nothing to clean up, the store installed it. */
    fun onUpdated() = Unit

    /** "Update" asked for (the crash card): the store's page, where updates come from. */
    fun checkNow() {
        val page = Intent(Intent.ACTION_VIEW, Uri.parse(BuildConfig.STORE_PAGE)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        try {
            context.startActivity(page)
        } catch (_: ActivityNotFoundException) {
            // No Play Store app to open market:// with: Play's web page.
            if (BuildConfig.PLAY) {
                val web = Uri.parse("https://play.google.com/store/apps/details?id=${context.packageName}")
                runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, web).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            }
        }
    }
}
