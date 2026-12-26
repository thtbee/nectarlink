// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

/**
 * When adding banking apps to Pause should offer Assist on demand (#931).
 * Kept apart from Android so it can be tested.
 */
internal object AssistOffer {
    /**
     * Whether Assist on demand could change secure settings, for the offer: the
     * permission is there, or this is the Google Play build, whose Elevated gives
     * itself the permission only once something that writes secure settings is on
     * (the banking app just picked, or this offer accepted).
     */
    fun settingsReachable(canChangeSettings: Boolean, play: Boolean): Boolean = canChangeSettings || play

    /**
     * Whether updating the banking Pause list should arm the one-time offer.
     *
     * Offered only when the user adds their first banking app (list goes from
     * empty to non-empty), once per device, and only when Assist on demand is
     * off and can actually work (Elevated set up, able to change secure
     * settings, and Elevated UI not hidden by a verified system service).
     */
    fun shouldOfferOnAdd(
        hadAppsBefore: Boolean,
        hasAppsNow: Boolean,
        alreadyOffered: Boolean,
        assistOnDemandEnabled: Boolean,
        elevatedSetUp: Boolean,
        canChangeSettings: Boolean,
        hideElevated: Boolean,
    ): Boolean = !hadAppsBefore &&
        hasAppsNow &&
        !alreadyOffered &&
        !assistOnDemandEnabled &&
        elevatedSetUp &&
        canChangeSettings &&
        !hideElevated

    /**
     * Whether a pending offer card should currently be shown in Settings.
     * Hides automatically if Assist on demand was turned on elsewhere, the
     * banking list was emptied, or Elevated is no longer usable or shown.
     */
    fun shouldShowCard(
        pending: Boolean,
        hasAppsNow: Boolean,
        assistOnDemandEnabled: Boolean,
        elevatedSetUp: Boolean,
        canChangeSettings: Boolean,
        hideElevated: Boolean,
    ): Boolean = pending &&
        hasAppsNow &&
        !assistOnDemandEnabled &&
        elevatedSetUp &&
        canChangeSettings &&
        !hideElevated
}
