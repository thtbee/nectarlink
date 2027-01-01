// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

/** The links that differ between builds ([Link]): the F-Droid build's, the same as the GitHub build's. */
internal object StoreLinks {
    const val DONATE = "https://buymeacoffee.com/thtbee_"
    const val REPO = "https://github.com/offhive/nectarlink"
    const val RELEASES = "https://github.com/offhive/nectarlink/releases"
    /** A filed report's issue: this, then its number. */
    const val ISSUES = "https://github.com/offhive/nectarlink/issues/"
    /** Settings links the repository's privacy page from the guide instead. */
    const val PRIVACY = ""
    /** The hosts these point at. */
    val HOSTS: Set<String> = setOf("buymeacoffee.com", "github.com")
}
