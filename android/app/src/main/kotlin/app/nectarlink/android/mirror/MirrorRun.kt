// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * Whether a stop for number [stop] ends the mirroring numbered [own] (`MirrorOptions.run`): it ends
 * that one and those before it. The core drops a stop for an earlier one, but a newer one may have
 * begun by the time the stop gets here. Without a number on either side it's for whatever is on, as
 * from a PC before 0.1.9. What this phone's user stops, a lock and a lost connection never ask this.
 */
internal fun endedBy(own: ULong?, stop: ULong?): Boolean = own == null || stop == null || own <= stop
