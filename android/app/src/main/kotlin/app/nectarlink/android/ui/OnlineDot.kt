// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R

/** The dot by a PC's name: filled in the app's colour while it's connected. In words for TalkBack. */
@Composable
internal fun OnlineDot(online: Boolean, modifier: Modifier = Modifier) {
    val color = if (online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline
    val words = stringResource(if (online) R.string.connected else R.string.not_connected)
    Canvas(modifier.size(10.dp).semantics { contentDescription = words }) { drawCircle(color) }
}
