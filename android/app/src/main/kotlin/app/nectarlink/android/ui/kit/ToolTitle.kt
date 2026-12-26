// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import androidx.compose.foundation.layout.Column
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import app.nectarlink.android.R

/** A tool's title: what it is, and under it which device it's for and whether that's connected. */
@Composable
fun ToolTitle(tool: String, deviceName: String, online: Boolean, modifier: Modifier = Modifier) {
    val state = stringResource(if (online) R.string.link_online else R.string.widget_pc_offline)
    Column(modifier.semantics(mergeDescendants = true) { heading() }) {
        Text(tool, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(
            "$deviceName · $state",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
