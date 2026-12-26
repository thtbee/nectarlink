// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

/**
 * The sections of a PC's card on Home the user folded (#659) before Home had cards of its own.
 * Read once, to fold the cards those sections became ([HomeLayoutRules.migrateLegacyHome]), and
 * left where they are so an older version still finds them.
 */
internal object HomeFolds {
    const val KEY = "folded_sections"

    const val SCREEN = "screen"
    const val TRANSFER = "transfer"
    const val SOUND = "sound"
    const val SYSTEM = "system"
}
