// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/** [ids] with each device that was paired again under the ID it has now; [replaced] is each old ID with the one after it. */
internal fun movedIds(ids: Set<String>, replaced: Map<String, String>): Set<String> = ids.mapTo(mutableSetOf()) { movedId(it, replaced) }

/** The ID the device [id] has now. Paired again more than once: on to the last one. */
internal fun movedId(id: String, replaced: Map<String, String>): String =
    generateSequence(id) { replaced[it] }.take(replaced.size + 1).last()
