// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * What tells an app's clones apart in the list a PC gets (#1513): the name the
 * phone shows for a clone where it differs from the app's own, else its number.
 * The app itself is the first, so its clones count from 2, in the order of their
 * Android users.
 */
internal object CloneNames {
    /** A clone of [pkg] in Android user [userId], which the phone calls [label]. */
    data class Clone(val pkg: String, val userId: Int, val label: String)

    /**
     * The number each of [clones] shows after the app's name; null for one with a name of
     * its own. [appLabels] is what the phone calls an app's own launcher entries (some have
     * more than one), empty when the main user doesn't have it.
     */
    fun numbers(clones: List<Clone>, appLabels: (String) -> Set<String>): Map<Clone, Int?> =
        clones.groupBy { it.pkg }.flatMap { (pkg, same) ->
            val own = appLabels(pkg)
            same.sortedBy { it.userId }.mapIndexed { index, clone ->
                val named = own.isNotEmpty() && clone.label.isNotBlank() && clone.label !in own
                clone to if (named) null else index + 2
            }
        }.toMap()
}
