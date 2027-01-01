// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.net.Uri

/**
 * What a question is about, as its intents' data. Android tells two PendingIntents, and two
 * screens of the same kind, apart by their data and never by their extras: with this, a
 * question's buttons only ever answer that question, and the next one doesn't change them.
 */
internal fun questionUri(kind: String, vararg about: String): Uri =
    Uri.fromParts("nectarlink", (listOf(kind) + about).joinToString("/") { Uri.encode(it) }, null)

/**
 * The group of a notification that leads somewhere of its own, or asks something: one for each,
 * named after its tag and what it's [about]. Android puts notifications without a group into one
 * bundle once there are a few, and a tap on that only opens the app and clears them all.
 */
internal fun ownGroup(vararg about: String): String = about.joinToString("/", prefix = "app.nectarlink/")
