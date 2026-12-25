// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import java.util.concurrent.ConcurrentHashMap

/**
 * The uninstalls a PC is still waiting for, in the Google Play build, where Android's
 * own dialog asks on the phone ([PhoneConfirm]). Each lasts as long as the PC waits;
 * after that the PC has said it wasn't uninstalled, so the notification no longer
 * opens the dialog.
 */
internal class UninstallAsks(private val now: () -> Long) {
    private val until = ConcurrentHashMap<String, Long>()

    /** A PC asked for [pkg], and waits [forMs]. */
    fun ask(pkg: String, forMs: Long) {
        until[pkg] = now() + forMs
    }

    /** Whether the PC still waits for [pkg]. */
    fun stillWanted(pkg: String): Boolean = until[pkg]?.let { now() < it } ?: false

    /** It's gone, or the PC stopped waiting. */
    fun done(pkg: String) {
        until.remove(pkg)
    }
}
