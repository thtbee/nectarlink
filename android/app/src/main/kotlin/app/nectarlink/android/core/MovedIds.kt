// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/** [ids] with each device that was paired again under the ID it has now; [replaced] is each old ID with the one after it. */
internal fun movedIds(ids: Set<String>, replaced: Map<String, String>): Set<String> = ids.mapTo(mutableSetOf()) { id ->
    // Paired again more than once: on to the ID it has now.
    generateSequence(id) { replaced[it] }.take(replaced.size + 1).last()
}
