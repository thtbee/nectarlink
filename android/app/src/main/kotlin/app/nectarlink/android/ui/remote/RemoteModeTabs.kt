// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.tileColor
import app.nectarlink.android.ui.kit.tileRadius
import app.nectarlink.android.ui.remote.pages.ControlPage

/** From this text size the four don't fit side by side: they scroll instead. */
private const val SCROLL_FROM_SCALE = 1.5f

/** And more pages than this: under 76 dp each, their names don't fit. */
private const val SCROLL_FROM_PAGES = 5

/** The narrowest tab in a row that scrolls. */
private val NARROW_TAB = 76.dp
private val WIDE_TAB = 96.dp
private val MOST_TAB = 140.dp

/** The pages of Control PC: an icon over a name each, all in one text size. More than fit scroll. */
@Composable
internal fun PageTabs(
    pages: List<ControlPage>,
    selected: String,
    nameOf: (ControlPage) -> String,
    onSelect: (ControlPage) -> Unit,
    modifier: Modifier = Modifier,
) {
    val large = LocalDensity.current.fontScale >= SCROLL_FROM_SCALE
    val scrolls = large || pages.size >= SCROLL_FROM_PAGES
    val scroll = rememberScrollState()
    // From where the row starts, as the scroll counts: the right in Arabic.
    val places = remember { HashMap<String, IntRange>() }
    val fromRight = LocalLayoutDirection.current == LayoutDirection.Rtl
    // With pages of one's own the one in use is in sight, also when it's opened from elsewhere.
    LaunchedEffect(selected, pages.size, scroll.maxValue) {
        if (pages.size < SCROLL_FROM_PAGES) return@LaunchedEffect
        val place = places[selected] ?: return@LaunchedEffect
        val seen = scroll.value..(scroll.value + scroll.viewportSize)
        if (place.first < seen.first) scroll.scrollTo(place.first) else if (place.last > seen.last) scroll.scrollTo(place.last - scroll.viewportSize)
    }
    val shape = RoundedCornerShape(tileRadius())
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier = modifier
            .fillMaxWidth()
            .then(if (scrolls) Modifier.horizontalScroll(scroll) else Modifier)
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        pages.forEach { page ->
            val picked = page.id == selected
            Column(
                modifier = (if (scrolls) Modifier.widthIn(min = if (large) WIDE_TAB else NARROW_TAB, max = MOST_TAB) else Modifier.weight(1f))
                    .onGloballyPositioned { at ->
                        val left = at.positionInParent().x.toInt()
                        val start = if (fromRight) (at.parentLayoutCoordinates?.size?.width ?: 0) - left - at.size.width else left
                        places[page.id] = start..(start + at.size.width)
                    }
                    .clip(shape)
                    .background(if (picked) scheme.primary else tileColor())
                    .then(cardBorder()?.let { Modifier.border(it, shape) } ?: Modifier)
                    .selectable(selected = picked, role = Role.Tab) { onSelect(page) }
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 6.dp, vertical = 6.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
            ) {
                val ink: Color = if (picked) scheme.onPrimary else scheme.onSurface
                Icon(painterResource(page.kind.icon), contentDescription = null, tint = ink, modifier = Modifier.size(NectarIconSize.Md))
                Text(
                    nameOf(page),
                    style = MaterialTheme.typography.labelMedium,
                    color = ink,
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
