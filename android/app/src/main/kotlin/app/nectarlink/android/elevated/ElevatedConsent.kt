// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * The Google Play build's rule for Elevated: it starts only for a user who read its
 * disclosure and continued (`Disclosures.Kind.Elevated`), however it would start
 * (Wireless debugging, Shizuku, root, or a PC on USB). The other builds have no
 * disclosure and start as set up.
 */
internal object ElevatedConsent {
    fun mayStart(play: Boolean, accepted: Boolean): Boolean = !play || accepted
}
