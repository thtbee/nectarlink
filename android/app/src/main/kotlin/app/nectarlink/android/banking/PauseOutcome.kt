// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

/**
 * One setting [BankingPause] turns off: whether it was on, whether Android
 * took the write, and what reading it back said (`null` when it couldn't be
 * read).
 */
internal data class PauseAttempt(val wasOn: Boolean, val written: Boolean, val onAfter: Boolean?) {
    /** Off now: as read back, else as the write said. */
    val offNow: Boolean get() = onAfter?.not() ?: written
}

/**
 * What a pause did, setting by setting (#931): which were on and are off now,
 * and which were on and stayed on (Android refused the write, or an OEM
 * turned it back on). Kept apart from Android so it can be tested.
 */
internal data class PauseOutcome<K>(val turnedOff: List<K>, val stayedOn: List<K>) {
    /**
     * Whether this counts as paused: everything that was on is off, or at
     * least some of it. When settings were on and none could be turned off,
     * nothing changed for the banking app, and saying "paused" would mislead.
     */
    val paused: Boolean get() = stayedOn.isEmpty() || turnedOff.isNotEmpty()

    /** What the settings card should say about it, if anything. */
    val shortfall: BankingPause.Shortfall?
        get() = when {
            stayedOn.isEmpty() -> null
            turnedOff.isEmpty() -> BankingPause.Shortfall.NOTHING
            else -> BankingPause.Shortfall.PARTLY
        }

    /**
     * Whether it stops mirroring and app windows: always, since a banking app
     * is in front whatever Android allowed, and its screen mustn't reach a PC.
     */
    val stopsMirroring: Boolean get() = true

    /**
     * Whether it stops Elevated's helper: only when paused. Only a resume
     * starts the helper again, and there's none without a pause.
     */
    val stopsElevated: Boolean get() = paused

    companion object {
        fun <K> of(attempts: List<Pair<K, PauseAttempt>>): PauseOutcome<K> {
            val wereOn = attempts.filter { it.second.wasOn }
            return PauseOutcome(
                turnedOff = wereOn.filter { it.second.offNow }.map { it.first },
                stayedOn = wereOn.filterNot { it.second.offNow }.map { it.first },
            )
        }

        /**
         * The settings still to turn back on after a resume: the ones that were
         * on before the pause and couldn't be restored. They stay saved, so a
         * later resume tries again instead of leaving them off for good.
         */
        fun <K> notRestored(saved: List<K>, wasOn: (K) -> Boolean, restore: (K) -> Boolean): List<K> =
            saved.filter { key -> wasOn(key) && !restore(key) }
    }
}
