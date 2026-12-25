// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AssistOfferTest {
    private fun offerOnAdd(
        hadAppsBefore: Boolean = false,
        hasAppsNow: Boolean = true,
        alreadyOffered: Boolean = false,
        assistOnDemandEnabled: Boolean = false,
        elevatedSetUp: Boolean = true,
        canChangeSettings: Boolean = true,
        hideElevated: Boolean = false,
    ) = AssistOffer.shouldOfferOnAdd(
        hadAppsBefore = hadAppsBefore,
        hasAppsNow = hasAppsNow,
        alreadyOffered = alreadyOffered,
        assistOnDemandEnabled = assistOnDemandEnabled,
        elevatedSetUp = elevatedSetUp,
        canChangeSettings = canChangeSettings,
        hideElevated = hideElevated,
    )

    private fun showCard(
        pending: Boolean = true,
        hasAppsNow: Boolean = true,
        assistOnDemandEnabled: Boolean = false,
        elevatedSetUp: Boolean = true,
        canChangeSettings: Boolean = true,
        hideElevated: Boolean = false,
    ) = AssistOffer.shouldShowCard(
        pending = pending,
        hasAppsNow = hasAppsNow,
        assistOnDemandEnabled = assistOnDemandEnabled,
        elevatedSetUp = elevatedSetUp,
        canChangeSettings = canChangeSettings,
        hideElevated = hideElevated,
    )

    @Test
    fun `offers when adding the first banking app with Elevated ready`() {
        assertTrue(offerOnAdd())
    }

    @Test
    fun `does not offer when banking apps were already chosen`() {
        assertFalse(offerOnAdd(hadAppsBefore = true, hasAppsNow = true))
    }

    @Test
    fun `does not offer when saving an empty list`() {
        assertFalse(offerOnAdd(hadAppsBefore = false, hasAppsNow = false))
    }

    @Test
    fun `only offers once per device`() {
        assertFalse(offerOnAdd(alreadyOffered = true))
    }

    @Test
    fun `does not offer when Assist on demand is already on`() {
        assertFalse(offerOnAdd(assistOnDemandEnabled = true))
    }

    @Test
    fun `does not offer when Elevated is not set up or cannot change settings`() {
        assertFalse(offerOnAdd(elevatedSetUp = false))
        assertFalse(offerOnAdd(canChangeSettings = false))
    }

    @Test
    fun `does not offer when Elevated is hidden by a system service`() {
        assertFalse(offerOnAdd(hideElevated = true))
    }

    @Test
    fun `card shows while pending and eligible`() {
        assertTrue(showCard())
    }

    @Test
    fun `card hides once answered, turned on, emptied, or unusable`() {
        assertFalse(showCard(pending = false))
        assertFalse(showCard(assistOnDemandEnabled = true))
        assertFalse(showCard(hasAppsNow = false))
        assertFalse(showCard(elevatedSetUp = false))
        assertFalse(showCard(canChangeSettings = false))
        assertFalse(showCard(hideElevated = true))
    }

    /** The Play build grants the permission once the feature is on, so the offer still comes before it's granted. */
    @Test
    fun playOffersBeforeTheSecureSettingsAreGranted() {
        assertTrue(AssistOffer.settingsReachable(canChangeSettings = false, play = true))
        assertTrue(AssistOffer.settingsReachable(canChangeSettings = true, play = false))
        assertFalse(AssistOffer.settingsReachable(canChangeSettings = false, play = false))
    }
}
