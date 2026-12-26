// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import kotlinx.coroutines.delay

/**
 * Waiting for WRITE_SECURE_SETTINGS after the Play build's Elevated asked its helper
 * for it ([Elevated.grantSecureSettings]): the helper answers before `pm grant` is
 * done, so what turned on looks again until it's there. And when it's given back.
 */
internal object SecureSettingsGrant {
    const val STEP_MS = 100L
    /** Up to 5 s: `pm grant` takes well under a second. */
    const val STEPS = 50

    /** Whether [granted] came true within [steps] looks [stepMs] apart. */
    suspend fun await(granted: () -> Boolean, steps: Int = STEPS, stepMs: Long = STEP_MS): Boolean {
        repeat(steps) {
            if (granted()) return true
            delay(stepMs)
        }
        return granted()
    }

    /**
     * Whether NectarLink gives WRITE_SECURE_SETTINGS back: in the Play build, once it
     * has it ([granted]) and nothing the user turned on writes secure settings any
     * more ([needed]). The other builds keep it as Elevated grants it.
     */
    fun givesBack(play: Boolean, needed: Boolean, granted: Boolean): Boolean = play && !needed && granted
}
