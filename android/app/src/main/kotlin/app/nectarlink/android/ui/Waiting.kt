// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ProgressIndicatorDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import app.nectarlink.android.ui.theme.LocalReducedMotion

/** A spinner that stands still under Reduce motion. */
@Composable
internal fun WaitingSpinner(
    modifier: Modifier = Modifier,
    strokeWidth: Dp = ProgressIndicatorDefaults.CircularStrokeWidth,
    color: Color = ProgressIndicatorDefaults.circularColor,
    trackColor: Color = ProgressIndicatorDefaults.circularIndeterminateTrackColor,
) {
    if (LocalReducedMotion.current) {
        CircularProgressIndicator({ 0.75f }, modifier, color = color, strokeWidth = strokeWidth, trackColor = trackColor)
    } else {
        CircularProgressIndicator(modifier, color = color, strokeWidth = strokeWidth, trackColor = trackColor)
    }
}

/** A waiting bar that stands still under Reduce motion. */
@Composable
internal fun WaitingBar(modifier: Modifier = Modifier) {
    if (LocalReducedMotion.current) LinearProgressIndicator({ 0.5f }, modifier) else LinearProgressIndicator(modifier)
}
