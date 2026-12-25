// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.view.KeyEvent
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.tileColor
import app.nectarlink.android.ui.kit.tileRadius

/** From this text size the four don't fit side by side: they scroll instead. */
private const val SCROLL_FROM_SCALE = 1.5f

private enum class ModeTab(val mode: RemoteMode, @DrawableRes val icon: Int, @StringRes val label: Int) {
    TOUCHPAD(RemoteMode.Touchpad, NectarIcons.TouchApp, R.string.remote_mode_touchpad),
    AIR(RemoteMode.AirMouse, NectarIcons.MouseCursorFilled, R.string.remote_mode_air),
    SLIDES(RemoteMode.Presentation, NectarIcons.Window, R.string.remote_mode_slides),
    SCREEN(RemoteMode.Screen, NectarIcons.Desktop, R.string.remote_mode_screen),
}

/** Touchpad, Air mouse, Slides, Screen: an icon over a label each, all in one text size. */
@Composable
internal fun RemoteModeTabs(selected: RemoteMode, onSelect: (RemoteMode) -> Unit, modifier: Modifier = Modifier) {
    val scrolls = LocalDensity.current.fontScale >= SCROLL_FROM_SCALE
    val shape = RoundedCornerShape(tileRadius())
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier = modifier
            .fillMaxWidth()
            .then(if (scrolls) Modifier.horizontalScroll(rememberScrollState()) else Modifier)
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        ModeTab.entries.forEach { tab ->
            val picked = tab.mode == selected
            Column(
                modifier = (if (scrolls) Modifier.widthIn(min = 96.dp) else Modifier.weight(1f))
                    .clip(shape)
                    .background(if (picked) scheme.primary else tileColor())
                    .then(cardBorder()?.let { Modifier.border(it, shape) } ?: Modifier)
                    .selectable(selected = picked, role = Role.Tab) { onSelect(tab.mode) }
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 6.dp, vertical = 6.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
            ) {
                val ink: Color = if (picked) scheme.onPrimary else scheme.onSurface
                Icon(painterResource(tab.icon), contentDescription = null, tint = ink, modifier = Modifier.size(NectarIconSize.Md))
                Text(
                    stringResource(tab.label),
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

/**
 * What a volume button does on a screen for the PC: Volume down is the next slide and Volume up
 * the one before while the slides' controls show ([presenting]). Anywhere else it's the phone's
 * volume, or what else the button is set to.
 */
internal fun slideForKey(keyCode: Int, presenting: Boolean): String? = when {
    !presenting -> null
    keyCode == KeyEvent.KEYCODE_VOLUME_DOWN -> "next"
    keyCode == KeyEvent.KEYCODE_VOLUME_UP -> "previous"
    else -> null
}
