// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.ui.WhatsNew
import app.nectarlink.android.ui.WhatsNewDot
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.cardBorder
import kotlinx.coroutines.launch

/** What Home's title row can show beside the title; Refresh always shows. */
internal enum class HomeHeaderAction { GUIDE, EDIT, WHATS_NEW, PAIR }

/** Which actions sit in the row, and which went into More options, in the order they show. */
internal data class HomeHeaderFit(val inRow: Set<HomeHeaderAction>, val inMenu: List<HomeHeaderAction>)

/** An icon button in the row, and the gap between the row's items. */
internal const val HOME_HEADER_ICON_DP = 40f
internal const val HOME_HEADER_GAP_DP = 2f

/**
 * Fits Home's title row in [availableDp] so the title ([titleDp] wide on one
 * line) is never cut (#1173). Long titles (Polish "Ekran główny") and a long
 * Guide label ([guideDp]) can't all share a phone's width with every action,
 * so actions move into a More options menu one by one until the title fits:
 * Guide first, then What's new, then Pair a device, then Edit. Refresh
 * stays. Only when even that doesn't fit is the title cut.
 */
internal fun fitHomeHeader(availableDp: Float, titleDp: Float, guideDp: Float, canEdit: Boolean): HomeHeaderFit {
    val all = listOfNotNull(
        HomeHeaderAction.GUIDE,
        if (canEdit) HomeHeaderAction.EDIT else null,
        HomeHeaderAction.WHATS_NEW,
        HomeHeaderAction.PAIR,
    )
    val moveOrder = all.sortedBy { MOVE_ORDER.indexOf(it) }
    fun width(action: HomeHeaderAction) = if (action == HomeHeaderAction.GUIDE) guideDp else HOME_HEADER_ICON_DP
    fun needed(moved: Int): Float {
        val menu = moveOrder.take(moved)
        val row = all - menu.toSet()
        // Refresh, plus More options once something is in it; a gap before each.
        val buttons = row.size + 1 + if (menu.isEmpty()) 0 else 1
        return titleDp + row.sumOf { width(it).toDouble() }.toFloat() +
            (buttons - row.size) * HOME_HEADER_ICON_DP + buttons * HOME_HEADER_GAP_DP
    }
    val moved = (0..moveOrder.size).firstOrNull { needed(it) <= availableDp } ?: moveOrder.size
    val menu = moveOrder.take(moved).toSet()
    return HomeHeaderFit(inRow = (all - menu).toSet(), inMenu = all.filter { it in menu })
}

private val MOVE_ORDER = listOf(
    HomeHeaderAction.GUIDE,
    HomeHeaderAction.WHATS_NEW,
    HomeHeaderAction.PAIR,
    HomeHeaderAction.EDIT,
)

/** Home's title with its actions; what doesn't fit beside the title goes into More options ([fitHomeHeader]). */
@Composable
internal fun HomeHeader(
    canEdit: Boolean,
    reducedMotion: Boolean,
    onOpenFeaturesGuide: () -> Unit,
    onEdit: () -> Unit,
    onOpenWhatsNew: () -> Unit,
    onRefresh: () -> Unit,
    onPairNew: () -> Unit,
) {
    val title = stringResource(R.string.home_title)
    val guideLabel = stringResource(R.string.home_guide_title)
    val titleStyle = MaterialTheme.typography.headlineMedium
    val guideStyle = MaterialTheme.typography.labelLarge
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    BoxWithConstraints(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 4.dp)) {
        val available = maxWidth.value
        val fit = remember(title, guideLabel, titleStyle, guideStyle, density, available, canEdit) {
            with(density) {
                // A pixel's slack each, so rounding never cuts the last letter.
                val titleDp = measurer.measure(title, titleStyle, maxLines = 1).size.width.toDp().value + 1f
                val guideText = measurer.measure(guideLabel, guideStyle, maxLines = 1).size.width.toDp().value + 1f
                val guideDp = maxOf(guideText + GUIDE_PADDING_DP * 2, ButtonDefaults.MinWidth.value)
                fitHomeHeader(available, titleDp, guideDp, canEdit)
            }
        }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(HOME_HEADER_GAP_DP.dp),
        ) {
            Text(
                title,
                style = titleStyle,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f).semantics { heading() },
            )
            if (HomeHeaderAction.GUIDE in fit.inRow) {
                TextButton(
                    onClick = onOpenFeaturesGuide,
                    contentPadding = PaddingValues(horizontal = GUIDE_PADDING_DP.dp, vertical = 4.dp),
                ) {
                    Text(guideLabel, maxLines = 1)
                }
            }
            if (HomeHeaderAction.EDIT in fit.inRow) {
                IconButton(onClick = onEdit, modifier = Modifier.size(HOME_HEADER_ICON_DP.dp)) {
                    Icon(
                        painter = painterResource(NectarIcons.Edit),
                        contentDescription = stringResource(R.string.home_edit),
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
            // What's new (#461), with a dot after an update brought something.
            if (HomeHeaderAction.WHATS_NEW in fit.inRow) {
                WhatsNewButton(onClick = onOpenWhatsNew, modifier = Modifier.size(HOME_HEADER_ICON_DP.dp))
            }
            RefreshButton(reducedMotion, onRefresh)
            if (HomeHeaderAction.PAIR in fit.inRow) {
                FilledTonalIconButton(onClick = onPairNew, modifier = Modifier.size(HOME_HEADER_ICON_DP.dp)) {
                    Icon(
                        painterResource(NectarIcons.QrScanner),
                        contentDescription = stringResource(R.string.home_pair_device),
                        modifier = Modifier.size(NectarIconSize.Lg),
                    )
                }
            }
            if (fit.inMenu.isNotEmpty()) {
                HomeHeaderMenu(
                    actions = fit.inMenu,
                    onOpenFeaturesGuide = onOpenFeaturesGuide,
                    onEdit = onEdit,
                    onOpenWhatsNew = onOpenWhatsNew,
                    onPairNew = onPairNew,
                )
            }
        }
    }
}

/** The Guide button's side padding, as before (#1173 measures with it). */
private const val GUIDE_PADDING_DP = 8f

/** A megaphone, with a dot while something is new. */
@Composable
private fun WhatsNewButton(onClick: () -> Unit, modifier: Modifier = Modifier) {
    val pending by WhatsNew.pending.collectAsStateWithLifecycle()
    val label = stringResource(R.string.update_whats_new)
    val dotLabel = stringResource(R.string.whats_new_dot)
    IconButton(
        onClick = onClick,
        modifier = modifier.semantics { contentDescription = if (pending) "$label, $dotLabel" else label },
    ) {
        Box {
            Icon(
                painterResource(NectarIcons.WhatsNew),
                contentDescription = null,
                modifier = Modifier.size(NectarIconSize.Lg),
            )
            if (pending) WhatsNewDot(Modifier.align(Alignment.TopEnd))
        }
    }
}

/** Reconnects and syncs with the PCs; spins once to say so. */
@Composable
private fun RefreshButton(reducedMotion: Boolean, onRefresh: () -> Unit) {
    val spin = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    IconButton(
        onClick = {
            onRefresh()
            if (!reducedMotion) {
                scope.launch {
                    spin.snapTo(0f)
                    spin.animateTo(360f, tween(700))
                }
            }
        },
        modifier = Modifier.size(HOME_HEADER_ICON_DP.dp),
    ) {
        Icon(
            painterResource(NectarIcons.Refresh),
            contentDescription = stringResource(R.string.action_refresh),
            modifier = Modifier.size(NectarIconSize.Lg).graphicsLayer { rotationZ = spin.value },
        )
    }
}

/** More options: the actions that didn't fit beside the title, with What's new's dot on it while that's inside. */
@Composable
private fun HomeHeaderMenu(
    actions: List<HomeHeaderAction>,
    onOpenFeaturesGuide: () -> Unit,
    onEdit: () -> Unit,
    onOpenWhatsNew: () -> Unit,
    onPairNew: () -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    val pending by WhatsNew.pending.collectAsStateWithLifecycle()
    val dotShown = pending && HomeHeaderAction.WHATS_NEW in actions
    val label = stringResource(R.string.home_more_options)
    val dotLabel = stringResource(R.string.whats_new_dot)
    Box {
        IconButton(
            onClick = { open = true },
            modifier = Modifier
                .size(HOME_HEADER_ICON_DP.dp)
                .semantics { contentDescription = if (dotShown) "$label, $dotLabel" else label },
        ) {
            Box {
                Icon(
                    painter = painterResource(NectarIcons.MoreVertical),
                    contentDescription = null,
                    modifier = Modifier.size(NectarIconSize.Lg),
                )
                if (dotShown) WhatsNewDot(Modifier.align(Alignment.TopEnd))
            }
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, border = cardBorder()) {
            actions.forEach { action ->
                val (text, onPick) = when (action) {
                    HomeHeaderAction.GUIDE -> stringResource(R.string.home_guide_title) to onOpenFeaturesGuide
                    HomeHeaderAction.EDIT -> stringResource(R.string.home_edit) to onEdit
                    HomeHeaderAction.WHATS_NEW -> stringResource(R.string.update_whats_new) to onOpenWhatsNew
                    HomeHeaderAction.PAIR -> stringResource(R.string.home_pair_device) to onPairNew
                }
                DropdownMenuItem(
                    text = { Text(text) },
                    trailingIcon = if (action == HomeHeaderAction.WHATS_NEW && pending) {
                        { WhatsNewDot() }
                    } else {
                        null
                    },
                    onClick = {
                        open = false
                        onPick()
                    },
                )
            }
        }
    }
}
