// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.ui.WhatsNew
import app.nectarlink.android.ui.WhatsNewDot
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.rememberWhatsNewOpener

/**
 * Home's title with Edit and a menu for the rest: pairing another device, the guide, What's new
 * and Refresh (which pulling the page down does too). Two buttons leave room for the title in
 * every language (#1173).
 */
@Composable
internal fun HomeHeader(
    /** There's a device whose cards can be arranged. */
    canEdit: Boolean,
    onOpenFeaturesGuide: () -> Unit,
    onEdit: () -> Unit,
    onRefresh: () -> Unit,
    onPairNew: () -> Unit,
) {
    Row(
        // The menu's dots end on the cards' right edge.
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            stringResource(R.string.home_title),
            style = MaterialTheme.typography.headlineSmall,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).semantics { heading() },
        )
        if (canEdit) {
            IconButton(onClick = onEdit, modifier = Modifier.offset(x = 12.dp).size(48.dp)) {
                Icon(
                    painterResource(NectarIcons.Edit),
                    contentDescription = stringResource(R.string.home_edit),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
        }
        HomeHeaderMenu(
            onOpenFeaturesGuide = onOpenFeaturesGuide,
            onRefresh = onRefresh,
            onPairNew = onPairNew,
            modifier = Modifier.offset(x = 12.dp),
        )
    }
}

@Composable
private fun HomeHeaderMenu(
    onOpenFeaturesGuide: () -> Unit,
    onRefresh: () -> Unit,
    onPairNew: () -> Unit,
    modifier: Modifier,
) {
    var open by remember { mutableStateOf(false) }
    // A dot after an update brought something (#461), on the menu and on its row.
    val news by WhatsNew.pending.collectAsStateWithLifecycle()
    val openWhatsNew = rememberWhatsNewOpener()
    val label = stringResource(R.string.home_more_options)
    val dotLabel = stringResource(R.string.whats_new_dot)
    Box(modifier) {
        IconButton(
            onClick = { open = true },
            modifier = Modifier.size(48.dp).semantics { contentDescription = if (news) "$label, $dotLabel" else label },
        ) {
            Box {
                Icon(painterResource(NectarIcons.MoreVertical), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                if (news) WhatsNewDot(Modifier.align(Alignment.TopEnd))
            }
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
            MenuRow(stringResource(R.string.home_pair_device), NectarIcons.QrScanner) {
                open = false
                onPairNew()
            }
            MenuRow(stringResource(R.string.guide_title), NectarIcons.Pref.Guide) {
                open = false
                onOpenFeaturesGuide()
            }
            DropdownMenuItem(
                text = { Text(stringResource(R.string.update_whats_new)) },
                leadingIcon = {
                    Icon(painterResource(NectarIcons.WhatsNew), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                },
                trailingIcon = if (news) ({ WhatsNewDot() }) else null,
                onClick = {
                    open = false
                    openWhatsNew()
                },
            )
            MenuRow(stringResource(R.string.action_refresh), NectarIcons.Refresh) {
                open = false
                onRefresh()
            }
        }
    }
}
