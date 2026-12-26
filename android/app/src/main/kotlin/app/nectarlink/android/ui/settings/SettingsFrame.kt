// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion

/** The bar's title: Graphite's serif, Bloom's heavier sans. */
@Composable
internal fun barTitleStyle(): TextStyle =
    if (LocalGraphiteTheme.current) MaterialTheme.typography.headlineSmall else MaterialTheme.typography.titleLarge

/** The big title at the top of Settings' home, before it shrinks into the bar. */
@Composable
internal fun heroTitleStyle(): TextStyle =
    if (LocalGraphiteTheme.current) MaterialTheme.typography.displaySmall else MaterialTheme.typography.headlineMedium

/** How far the content scrolls before the bar draws its line and shows a collapsed title. */
private val LIFT_AT = 4.dp

/**
 * The bar at the top of a page: Back, the title, and on the right whatever the page adds.
 * [titleShown] lets a page with its own big header keep the title out of the bar until
 * that header has scrolled away. [lifted] draws a hairline under it once rows pass under.
 */
@Composable
internal fun SettingsTopBar(
    title: String,
    onBack: (() -> Unit)?,
    titleShown: Boolean = true,
    lifted: Boolean = false,
    actions: @Composable () -> Unit = {},
) {
    val reduced = LocalReducedMotion.current
    Column(Modifier.fillMaxWidth()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.fillMaxWidth().height(64.dp).padding(horizontal = 4.dp),
        ) {
            if (onBack != null) {
                IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
                    Icon(painterResource(NectarIcons.Pref.Back), contentDescription = stringResource(R.string.action_back))
                }
            } else {
                Spacer(Modifier.size(12.dp))
            }
            BarTitle(title, titleShown, reduced, Modifier.weight(1f).padding(start = 4.dp, end = 8.dp))
            actions()
        }
        if (lifted) {
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        } else {
            Spacer(Modifier.height(1.dp))
        }
    }
}

/** The bar's title, fading in once a page's own big header has scrolled away. */
@Composable
private fun BarTitle(title: String, shown: Boolean, reduced: Boolean, modifier: Modifier) {
    Box(modifier) {
        AnimatedVisibility(
            visible = shown,
            enter = if (reduced) fadeIn(Motion.fade(Motion.FAST)) else fadeIn(Motion.fade()) + slideInVertically(Motion.standard()) { it / 4 },
            exit = if (reduced) fadeOut(Motion.fade(Motion.FAST)) else fadeOut(Motion.fade(Motion.FAST)) + slideOutVertically(Motion.standard()) { it / 4 },
        ) {
            Text(
                title,
                style = barTitleStyle(),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
        }
    }
}

/**
 * One page of Settings: the bar, then the page's cards in a scrolling column that keeps
 * clear of the dock. Rows on it can be landed on: [highlight] scrolls to its row and
 * lights it. On a wide screen the column stays at a readable width.
 */
@Composable
internal fun SettingsPageFrame(
    page: SettingsPage,
    title: String,
    onBack: (() -> Unit)?,
    highlight: SettingsHighlight?,
    onHighlightShown: (SettingsHighlight) -> Unit,
    bottomPadding: Dp,
    modifier: Modifier = Modifier,
    scroll: ScrollState = rememberScrollState(),
    /** A big header that holds the title, which shows in the bar once it's scrolled past. */
    header: (@Composable () -> Unit)? = null,
    actions: @Composable () -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    val anchors = remember { RowAnchors() }
    val density = LocalDensity.current
    val liftPx = with(density) { LIFT_AT.toPx() }
    val headerPx = with(density) { 56.dp.toPx() }
    val lifted by remember(scroll) { derivedStateOf { scroll.value > liftPx } }
    val headerGone by remember(scroll) { derivedStateOf { scroll.value > headerPx } }
    val viewport = remember { intArrayOf(0) }
    var flash by remember { androidx.compose.runtime.mutableStateOf<SettingsHighlight?>(null) }
    RowLanding(
        page = page,
        highlight = highlight,
        anchors = anchors,
        scroll = scroll,
        viewportHeight = { viewport[0] },
        onFlash = {
            flash = it
            onHighlightShown(it)
        },
    )
    Column(modifier.fillMaxSize()) {
        SettingsTopBar(
            title = title,
            onBack = onBack,
            titleShown = header == null || headerGone,
            lifted = lifted,
            actions = actions,
        )
        Box(
            Modifier
                .fillMaxWidth()
                .weight(1f)
                .onSizeChanged { viewport[0] = it.height },
            contentAlignment = Alignment.TopCenter,
        ) {
            ProvideRowLanding(anchors, flash) {
                Column(
                    Modifier
                        .fillMaxSize()
                        .verticalScroll(scroll),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Column(
                        Modifier
                            .widthIn(max = 720.dp)
                            .fillMaxWidth()
                            .onGloballyPositioned { anchors.content = it }
                            .padding(start = 16.dp, end = 16.dp, bottom = bottomPadding),
                    ) {
                        header?.invoke()
                        content()
                    }
                }
            }
        }
    }
}
