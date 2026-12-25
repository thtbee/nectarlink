// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.core.PairingState

/**
 * The 5 steps of the first-run setup walkthrough.
 */
enum class WalkthroughStep(val index: Int, @StringRes val titleRes: Int) {
    Welcome(0, R.string.walkthrough_welcome_title),
    Permissions(1, R.string.walkthrough_permissions_title),
    Pair(2, R.string.walkthrough_pair_title),
    PowerLevel(3, R.string.walkthrough_power_title),
    Done(4, R.string.walkthrough_done_title),
    ;

    val next: WalkthroughStep?
        get() = entries.getOrNull(index + 1)

    val previous: WalkthroughStep?
        get() = entries.getOrNull(index - 1)

    companion object {
        fun fromIndex(index: Int): WalkthroughStep =
            entries.firstOrNull { it.index == index.coerceIn(0, entries.lastIndex) } ?: Welcome
    }
}

/** Whether a pairing goes on that the pairing step has something to show for. */
internal fun pairsNow(pairing: PairingState): Boolean = when (pairing) {
    PairingState.Joining, is PairingState.Connecting, is PairingState.Comparing, is PairingState.Confirmed -> true
    PairingState.Idle, is PairingState.Paired, is PairingState.Failed -> false
}

/**
 * Persisted walkthrough flags stored in shared preferences.
 */
@androidx.compose.runtime.Immutable
data class WalkthroughPersistence(
    val completed: Boolean = false,
    val currentStepIndex: Int = 0,
    val whatsNewGuideDismissed: Boolean = false,
) {
    val currentStep: WalkthroughStep
        get() = WalkthroughStep.fromIndex(currentStepIndex)

    fun goToStep(step: WalkthroughStep): WalkthroughPersistence =
        copy(currentStepIndex = step.index)

    fun dismissWhatsNewGuide(): WalkthroughPersistence = copy(
        whatsNewGuideDismissed = true,
    )
}

/**
 * Startup decision for whether to show the walkthrough or go straight to Home.
 */
@androidx.compose.runtime.Immutable
data class StartupWalkthroughResolution(
    val showWalkthrough: Boolean,
    val initialStep: WalkthroughStep,
    val markCompletedAutomatically: Boolean,
    val showWhatsNewGuideBanner: Boolean,
)

/**
 * Resolves walkthrough behavior once core state is ready:
 * - Fresh install (`!completed && step == 0 && !hasPairedDevices`) opens Walkthrough at Welcome.
 * - Mid-walkthrough (`!completed && step > 0`) resumes at `currentStep` even after pairing a PC in Step 2.
 * - Existing paired user upgrading (`!completed && step == 0 && hasPairedDevices`) skips forced walkthrough,
 *   marks `completed = true` automatically, and shows a dismissible Features guide card on Home.
 * - Completed user (`completed == true`) stays on Home.
 */
fun resolveStartupWalkthrough(
    persistence: WalkthroughPersistence,
    hasPairedDevices: Boolean,
    walkthroughAlreadyActive: Boolean = false,
): StartupWalkthroughResolution {
    if (persistence.completed) {
        return StartupWalkthroughResolution(
            showWalkthrough = false,
            initialStep = WalkthroughStep.Welcome,
            markCompletedAutomatically = false,
            showWhatsNewGuideBanner = !persistence.whatsNewGuideDismissed && hasPairedDevices,
        )
    }
    if (persistence.currentStepIndex > 0 || walkthroughAlreadyActive) {
        return StartupWalkthroughResolution(
            showWalkthrough = true,
            initialStep = persistence.currentStep,
            markCompletedAutomatically = false,
            showWhatsNewGuideBanner = false,
        )
    }
    if (hasPairedDevices) {
        return StartupWalkthroughResolution(
            showWalkthrough = false,
            initialStep = WalkthroughStep.Welcome,
            markCompletedAutomatically = true,
            showWhatsNewGuideBanner = !persistence.whatsNewGuideDismissed,
        )
    }
    return StartupWalkthroughResolution(
        showWalkthrough = true,
        initialStep = WalkthroughStep.Welcome,
        markCompletedAutomatically = false,
        showWhatsNewGuideBanner = false,
    )
}
