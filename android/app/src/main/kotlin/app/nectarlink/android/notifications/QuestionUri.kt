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
