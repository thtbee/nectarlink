// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.theme

import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.SpringSpec
import androidx.compose.animation.core.TweenSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import kotlin.math.sqrt

/**
 * The app's motion (docs/design/tokens.json "motion"): springs move things, so a movement can
 * be caught and turned around halfway, and durations are only for fades. With Android's
 * animations off Compose finishes all of these at once.
 */
object Motion {
    const val FAST = Tokens.FADE_FAST_MS
    const val NORMAL = Tokens.FADE_NORMAL_MS
    const val PRESS_SCALE = Tokens.PRESS_SCALE

    /** Compose wants the share of critical damping, the tokens give the damping itself. */
    private fun ratio(stiffness: Float, damping: Float): Float = damping / (2f * sqrt(stiffness))

    private val gentleRatio = ratio(Tokens.SPRING_GENTLE_STIFFNESS, Tokens.SPRING_GENTLE_DAMPING)
    private val standardRatio = ratio(Tokens.SPRING_STANDARD_STIFFNESS, Tokens.SPRING_STANDARD_DAMPING)
    private val snappyRatio = ratio(Tokens.SPRING_SNAPPY_STIFFNESS, Tokens.SPRING_SNAPPY_DAMPING)

    /** Pages and panels. */
    fun <T> gentle(visibilityThreshold: T? = null): SpringSpec<T> =
        spring(gentleRatio, Tokens.SPRING_GENTLE_STIFFNESS, visibilityThreshold)

    /** Cards, sheets and anything that opens in place. */
    fun <T> standard(visibilityThreshold: T? = null): SpringSpec<T> =
        spring(standardRatio, Tokens.SPRING_STANDARD_STIFFNESS, visibilityThreshold)

    /** Presses, chips and switches. */
    fun <T> snappy(visibilityThreshold: T? = null): SpringSpec<T> =
        spring(snappyRatio, Tokens.SPRING_SNAPPY_STIFFNESS, visibilityThreshold)

    fun <T> fade(ms: Int = NORMAL, delayMs: Int = 0): TweenSpec<T> = tween(ms, delayMs, FastOutSlowInEasing)

    /** [spec], or an instant change with reduced motion. */
    fun <T> orSnap(reduced: Boolean, spec: FiniteAnimationSpec<T>): FiniteAnimationSpec<T> = if (reduced) snap() else spec
}
