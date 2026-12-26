// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.annotation.DrawableRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor

/**
 * Add cards bottom sheet that also doubles as a complete list editor ("On Home"
 * with Move up / Move down / Hide) for users who prefer not to arrange on the page.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HomeGallerySheet(
    layout: HomeLayout,
    kind: HomeDeviceKind,
    /** LocalSend and clipboard history are on: their cards need them. */
    localSendEnabled: Boolean,
    clipboardHistoryEnabled: Boolean,
    newCardIds: Set<String>,
    onAddCard: (String) -> Unit,
    onHideCard: (String) -> Unit,
    onMoveCard: (cardId: String, delta: Int) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val catalogue = HomeLayoutRules.catalogueFor(kind)
    val specById = catalogue.associateBy { it.id }
    val normalized = HomeLayoutRules.normalize(layout.cards)
    val notOnHome = normalized.filter { it.hidden && specById[it.id] != null }
    val onHome = normalized.filter { !it.hidden && specById[it.id] != null }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = glassModalContainerColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = glassModalScrimColor(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.home_add_cards),
                        style = MaterialTheme.typography.titleLarge,
                    )
                    Text(
                        text = stringResource(R.string.home_add_cards_subtitle),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                TextButton(onClick = onDismiss) {
                    Text(stringResource(R.string.home_done))
                }
            }

            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 520.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                item(key = "header_not_on_home") {
                    Text(
                        text = stringResource(R.string.home_gallery_not_on_home),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 6.dp, bottom = 2.dp),
                    )
                }
                if (notOnHome.isEmpty()) {
                    item(key = "empty_not_on_home") {
                        Text(
                            text = stringResource(R.string.home_gallery_all_added),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(vertical = 8.dp),
                        )
                    }
                } else {
                    itemsIndexed(notOnHome, key = { _, card -> "add_${card.id}" }) { _, card ->
                        val spec = specById.getValue(card.id)
                        val note = requirementNote(card.id, localSendEnabled, clipboardHistoryEnabled)
                        GalleryAddRow(
                            cardId = card.id,
                            spec = spec,
                            isNew = card.id in newCardIds,
                            requirementNote = note,
                            onAdd = { onAddCard(card.id) },
                        )
                    }
                }

                item(key = "header_on_home") {
                    Text(
                        text = stringResource(R.string.home_gallery_on_home),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 12.dp, bottom = 2.dp),
                    )
                }
                itemsIndexed(onHome, key = { _, card -> "on_${card.id}" }) { idx, card ->
                    val spec = specById.getValue(card.id)
                    val canUp = HomeLayoutRules.canMoveStep(layout, card.id, -1, visibleLanes = 1)
                    val canDown = HomeLayoutRules.canMoveStep(layout, card.id, +1, visibleLanes = 1)
                    GalleryOrderRow(
                        title = stringResource(homeCardTitleRes(card.id)),
                        subtitle = stringResource(if (spec.hideable) cardSizeNameRes(card.size) else R.string.home_always_on_home),
                        icon = homeCardIcon(card.id),
                        onMoveUp = if (canUp && idx > 0) ({ onMoveCard(card.id, -1) }) else null,
                        onMoveDown = if (canDown && idx < onHome.lastIndex) ({ onMoveCard(card.id, +1) }) else null,
                        onHide = if (spec.hideable) ({ onHideCard(card.id) }) else null,
                    )
                }
            }
        }
    }
}

@Composable
private fun requirementNote(cardId: String, localSendEnabled: Boolean, clipboardHistoryEnabled: Boolean): String? = when (cardId) {
    HomeCardIds.LOCAL_SEND -> if (!localSendEnabled) stringResource(R.string.home_need_localsend) else null
    HomeCardIds.CLIPBOARD -> if (!clipboardHistoryEnabled) stringResource(R.string.home_need_clipboard_history) else null
    else -> null
}

@Composable
private fun GalleryAddRow(
    cardId: String,
    spec: CardSpec,
    isNew: Boolean,
    requirementNote: String?,
    onAdd: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val title = stringResource(homeCardTitleRes(cardId))
    val desc = stringResource(homeCardDescriptionRes(cardId))
    val sizesText = spec.sizes.joinToString(" · ") {
        when (it) {
            CardSize.S -> "S"
            CardSize.M -> "M"
            CardSize.L -> "L"
        }
    }
    Surface(
        shape = RoundedCornerShape(20.dp),
        color = scheme.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // A small drawing of a card.
            Surface(
                shape = RoundedCornerShape(12.dp),
                color = scheme.surface,
                border = BorderStroke(1.dp, scheme.outlineVariant),
                modifier = Modifier.size(width = 76.dp, height = 58.dp),
            ) {
                Column(
                    modifier = Modifier.padding(7.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Icon(
                        painter = painterResource(homeCardIcon(cardId)),
                        contentDescription = null,
                        tint = scheme.primary,
                        modifier = Modifier.size(NectarIconSize.Xs),
                    )
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .height(5.dp)
                            .clip(RoundedCornerShape(3.dp))
                            .background(scheme.surfaceContainerHighest),
                    )
                    Box(
                        Modifier
                            .fillMaxWidth(0.72f)
                            .height(5.dp)
                            .clip(RoundedCornerShape(3.dp))
                            .background(scheme.surfaceContainerHighest),
                    )
                    Box(
                        Modifier
                            .fillMaxWidth(0.86f)
                            .height(5.dp)
                            .clip(RoundedCornerShape(3.dp))
                            .background(scheme.surfaceContainerHighest),
                    )
                }
            }
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.titleSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (isNew) {
                        Surface(
                            shape = RoundedCornerShape(8.dp),
                            color = scheme.primaryContainer,
                            contentColor = scheme.onPrimaryContainer,
                        ) {
                            Text(
                                text = stringResource(R.string.home_card_new),
                                style = MaterialTheme.typography.labelSmall,
                                modifier = Modifier.padding(horizontal = 6.dp, vertical = 1.dp),
                            )
                        }
                    }
                }
                Text(
                    text = desc,
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (spec.sizes.size > 1) {
                    Text(
                        text = sizesText,
                        style = MaterialTheme.typography.labelSmall,
                        color = scheme.onSurfaceVariant,
                    )
                }
                if (requirementNote != null) {
                    Text(
                        text = requirementNote,
                        style = MaterialTheme.typography.labelSmall,
                        color = scheme.primary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Button(
                onClick = onAdd,
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                modifier = Modifier.heightIn(min = 36.dp),
            ) {
                Icon(painterResource(NectarIcons.Add), contentDescription = null, modifier = Modifier.size(NectarIconSize.Xs))
                Spacer(Modifier.width(4.dp))
                Text(stringResource(R.string.home_add), style = MaterialTheme.typography.labelMedium)
            }
        }
    }
}

@Composable
internal fun GalleryEditorRow(
    title: String,
    subtitle: String,
    @DrawableRes icon: Int,
    actions: @Composable () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    Surface(
        shape = RoundedCornerShape(18.dp),
        color = scheme.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 14.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Icon(
                painter = painterResource(icon),
                contentDescription = null,
                tint = scheme.primary,
                modifier = Modifier.size(NectarIconSize.Sm),
            )
            Spacer(Modifier.width(6.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            actions()
        }
    }
}

@Composable
internal fun GalleryOrderRow(
    title: String,
    subtitle: String,
    @DrawableRes icon: Int,
    onMoveUp: (() -> Unit)?,
    onMoveDown: (() -> Unit)?,
    onHide: (() -> Unit)?,
    extraAction: @Composable () -> Unit = {},
) {
    GalleryEditorRow(title, subtitle, icon) {
        IconButton(
            onClick = { onMoveUp?.invoke() },
            enabled = onMoveUp != null,
            modifier = Modifier.size(34.dp),
        ) {
            Icon(
                painter = painterResource(NectarIcons.ArrowUp),
                contentDescription = stringResource(R.string.home_move_card_up, title),
                modifier = Modifier.size(NectarIconSize.Sm),
            )
        }
        IconButton(
            onClick = { onMoveDown?.invoke() },
            enabled = onMoveDown != null,
            modifier = Modifier.size(34.dp),
        ) {
            Icon(
                painter = painterResource(NectarIcons.ArrowDown),
                contentDescription = stringResource(R.string.home_move_card_down, title),
                modifier = Modifier.size(NectarIconSize.Sm),
            )
        }
        extraAction()
        if (onHide != null) {
            TextButton(
                onClick = onHide,
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                modifier = Modifier.heightIn(min = 34.dp),
            ) {
                Text(
                    text = stringResource(R.string.home_hide),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
    }
}
