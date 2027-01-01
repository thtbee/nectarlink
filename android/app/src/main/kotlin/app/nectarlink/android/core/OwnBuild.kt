// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/**
 * What this phone can tell its PCs about updates from the version it runs itself. What it saw in
 * a feed is forgotten when it updates, and its next look can be a day away: a PC that was off
 * meanwhile hears of the version when it connects.
 */
internal object OwnBuild {
    private val PUBLISHED = Regex("[0-9]+\\.[0-9]+\\.[0-9]+(-nightly\\.[0-9]+)?")

    /** The channel [version] is out on, or null for a build that isn't published (a canary, a test build). */
    fun channel(version: String): String? = when {
        !PUBLISHED.matches(version) -> null
        "-nightly." in version -> "nightly"
        else -> "stable"
    }
}
