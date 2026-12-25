// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.content.Context
import android.os.Build
import android.view.accessibility.AccessibilityManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext

/** Whether TalkBack (or anything like it) reads what's under the finger, as it changes. */
@Composable
internal fun rememberTouchExploration(): Boolean {
    val context = LocalContext.current
    val manager = remember(context) {
        context.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager
    }
    var exploring by remember(manager) { mutableStateOf(manager?.isTouchExplorationEnabled == true) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { exploring = it }
        manager?.addTouchExplorationStateChangeListener(listener)
        exploring = manager?.isTouchExplorationEnabled == true
        onDispose { manager?.removeTouchExplorationStateChangeListener(listener) }
    }
    return exploring
}

/**
 * How long controls that hide by themselves stay up, [usualMs] for most: null, for as long as
 * they're wanted, under TalkBack, whose moves over them aren't touches; longer for who asked
 * Android for more time to act.
 */
@Composable
internal fun rememberControlsTimeout(usualMs: Long): Long? {
    val context = LocalContext.current
    val exploring = rememberTouchExploration()
    return remember(context, exploring, usualMs) {
        val manager = context.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager
        val recommended = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && manager != null) {
            manager.getRecommendedTimeoutMillis(
                usualMs.toInt(),
                AccessibilityManager.FLAG_CONTENT_CONTROLS or AccessibilityManager.FLAG_CONTENT_ICONS,
            )
        } else {
            0
        }
        controlsTimeout(usualMs, exploring, recommended)
    }
}

internal fun controlsTimeout(usualMs: Long, exploring: Boolean, recommendedMs: Int): Long? =
    if (exploring) null else maxOf(usualMs, recommendedMs.toLong())
