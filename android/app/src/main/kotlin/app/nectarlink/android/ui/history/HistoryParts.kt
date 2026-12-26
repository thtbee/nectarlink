// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.history

import androidx.annotation.DrawableRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.home.previewBitmap
import app.nectarlink.android.ui.home.previewBitmapCache
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.cardLine
import app.nectarlink.android.ui.kit.cardRadius
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** One thing a row's menu does. */
@Immutable
internal data class RowMenuItem(val label: String, val enabled: Boolean = true, val onClick: () -> Unit)

/**
 * A row of the Timeline or the clipboard history: what it is, its words, and where it came from.
 * A tap does the one thing it's for; the rest is in the menu at its end. The rows of a group make
 * one card: the [first] and [last] have its corners.
 */
@Composable
internal fun HistoryItemRow(
    @DrawableRes icon: Int,
    title: String,
    meta: String,
    titleLines: Int,
    first: Boolean,
    last: Boolean,
    menu: List<RowMenuItem>,
    /** Null where a tap has nothing to do. */
    onClick: (() -> Unit)?,
    onClickLabel: String? = null,
    picture: ImageBitmap? = null,
    modifier: Modifier = Modifier,
) {
    val radius = cardRadius()
    val scheme = MaterialTheme.colorScheme
    val top = if (first) radius else 0.dp
    val bottom = if (last) radius else 0.dp
    Column(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(topStart = top, topEnd = top, bottomStart = bottom, bottomEnd = bottom))
            .background(scheme.surfaceContainer),
    ) {
        // Graphite's cards are paper on paper: a line opens and closes the group.
        if (first && cardLine().alpha > 0f) HorizontalDivider(color = cardLine())
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClickLabel = onClickLabel, onClick = onClick) else Modifier)
                .heightIn(min = 56.dp)
                .padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (picture != null) {
                Image(
                    picture,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.size(40.dp).clip(MaterialTheme.shapes.small),
                )
            } else {
                Icon(painterResource(icon), contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(NectarIconSize.Md))
            }
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.bodyMedium, maxLines = titleLines, overflow = TextOverflow.Ellipsis)
                Text(
                    meta,
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            RowMenu(title, menu)
        }
        when {
            !last -> HorizontalDivider(Modifier.padding(start = 16.dp, end = 16.dp), color = scheme.outlineVariant.copy(alpha = 0.6f))
            cardLine().alpha > 0f -> HorizontalDivider(color = cardLine())
        }
    }
}

@Composable
private fun RowMenu(title: String, items: List<RowMenuItem>) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }, modifier = Modifier.size(48.dp)) {
            Icon(
                painterResource(NectarIcons.MoreVertical),
                contentDescription = stringResource(R.string.history_row_options, title),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(NectarIconSize.Md),
            )
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
            items.forEach { item ->
                DropdownMenuItem(
                    text = { Text(item.label) },
                    enabled = item.enabled,
                    onClick = {
                        open = false
                        item.onClick()
                    },
                )
            }
        }
    }
}

/** A copied picture, small, from the cache or read once ([previewBitmapCache]). */
@Composable
internal fun clipPicture(id: String?, load: suspend (String) -> ByteArray?): ImageBitmap? {
    val picture by produceState(initialValue = id?.let { previewBitmapCache.get(it) }, id) {
        if (id == null) {
            value = null
            return@produceState
        }
        value = previewBitmapCache.get(id) ?: run {
            val bytes = load(id) ?: return@produceState
            withContext(Dispatchers.Default) { previewBitmap(bytes)?.asImageBitmap() }?.also { previewBitmapCache.put(id, it) }
        }
    }
    return picture
}

/** A page with nothing to list, and why. */
@Composable
internal fun NothingHere(text: String, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 64.dp), contentAlignment = Alignment.Center) {
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }
}
