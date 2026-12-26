// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

/**
 * The links that differ between builds ([Link]): the Google Play build's. It
 * links neither donations (Play's payments policy) nor the code with its APKs,
 * so those stay empty, and [Link.open] opens nothing empty. It links the
 * website's privacy page (Settings › About), which Play asks for.
 */
internal object StoreLinks {
    const val DONATE = ""
    const val REPO = ""
    const val RELEASES = ""
    /** Reports still go to the report service; the app doesn't link their issues on GitHub. */
    const val ISSUES = ""
    const val PRIVACY = "https://nectarlink.org/privacy"
    /** The hosts these point at. */
    val HOSTS: Set<String> = setOf("nectarlink.org")
}
