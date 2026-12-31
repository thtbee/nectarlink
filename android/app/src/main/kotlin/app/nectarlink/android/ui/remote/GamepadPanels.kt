// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.annotation.StringRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.kit.segmentShape
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion

/** The Gamepad's name at the top: the PC's, or the controller's attached to the phone. Opens [GamepadOptionsPanel]. */
@Composable
internal fun GamepadPill(name: String, maxWidth: Dp, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val graphite = LocalGraphiteTheme.current
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(if (graphite) 3.dp else 20.dp)
    val description = stringResource(R.string.gamepad_options, name)
    Box(
        contentAlignment = Alignment.Center,
        modifier = modifier
            .height(48.dp)
            .widthIn(max = maxWidth)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = description },
    ) {
        Surface(
            shape = shape,
            color = if (graphite) colors.surface else colors.surfaceContainerHigh,
            contentColor = colors.onSurface,
            border = if (graphite) BorderStroke(1.dp, colors.outline) else null,
            modifier = Modifier.height(40.dp),
        ) {
            Row(
                Modifier.padding(horizontal = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(painterResource(NectarIcons.Gamepad), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm))
                Text(
                    name,
                    style = MaterialTheme.typography.labelLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                Icon(painterResource(NectarIcons.ExpandMore), contentDescription = null, modifier = Modifier.size(NectarIconSize.Xs))
            }
        }
    }
}

/** A line or two in the middle of the pad, between the thumbs. Takes no touches. */
@Composable
internal fun GamepadMessage(title: String?, text: String?, waiting: Boolean, modifier: Modifier = Modifier) {
    Column(
        modifier.width(270.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (title != null) {
            Text(
                title,
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSurface,
                textAlign = TextAlign.Center,
            )
        }
        if (text != null) {
            Text(
                text,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
        if (waiting) {
            Spacer(Modifier.height(12.dp))
            val bar = Modifier.width(96.dp)
            if (LocalReducedMotion.current) LinearProgressIndicator(progress = { 1f }, modifier = bar) else LinearProgressIndicator(bar)
        }
    }
}

@Composable
internal fun PadCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val graphite = LocalGraphiteTheme.current
    val colors = MaterialTheme.colorScheme
    Surface(
        shape = RoundedCornerShape(if (graphite) 6.dp else 28.dp),
        color = if (graphite) colors.surface else colors.surfaceContainerHigh,
        contentColor = colors.onSurface,
        border = if (graphite) BorderStroke(1.dp, colors.outline) else null,
        modifier = modifier.widthIn(max = 400.dp),
    ) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 20.dp), content = content)
    }
}

@Composable
internal fun CardTitle(text: String) {
    val type = MaterialTheme.typography
    Text(
        text,
        style = if (LocalGraphiteTheme.current) type.headlineSmall else type.titleLarge,
        modifier = Modifier.semantics { heading() },
    )
}

/**
 * Why the PC takes no controller, for what the user has to do something about: [status] is
 * [Core.PadAccess.Denied], [Core.PadAccess.DriverMissing] or [Core.PadAccess.Failed].
 */
@Composable
internal fun GamepadCard(
    status: Core.PadAccess,
    pcName: String,
    onRetry: () -> Unit,
    onOpenDownload: () -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val (title, text) = when (status) {
        Core.PadAccess.Denied ->
            stringResource(R.string.remote_denied_title, pcName) to stringResource(R.string.remote_denied_text, pcName)
        Core.PadAccess.DriverMissing ->
            stringResource(R.string.gamepad_driver_title, pcName) to stringResource(R.string.gamepad_driver_text, pcName)
        else -> stringResource(R.string.gamepad_failed, pcName) to null
    }
    PadCard(modifier) {
        CardTitle(title)
        if (text != null) {
            Text(
                text,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
        FlowRow(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = onClose) { Text(stringResource(R.string.gamepad_close)) }
            when (status) {
                // The PC is asked again by itself.
                Core.PadAccess.Denied -> {}
                Core.PadAccess.DriverMissing -> {
                    OutlinedButton(onClick = onRetry) { Text(stringResource(R.string.gamepad_retry)) }
                    Button(onClick = onOpenDownload) { Text(stringResource(R.string.gamepad_open_download, pcName)) }
                }
                else -> Button(onClick = onRetry) { Text(stringResource(R.string.gamepad_retry)) }
            }
        }
    }
}

/** What can be picked for the pad, over it. [autoHide] is null without a controller attached to the phone. */
@Composable
internal fun GamepadOptionsPanel(
    title: String,
    options: GamepadOptions,
    onOptions: (GamepadOptions) -> Unit,
    autoHide: Boolean?,
    onAutoHide: (Boolean) -> Unit,
    onHideControls: () -> Unit,
    onLeave: () -> Unit,
    onDone: () -> Unit,
    onCustomize: () -> Unit,
    /** The pad lies over the PC's picture, where how solid it is can be picked. */
    overPicture: Boolean = false,
) {
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black.copy(alpha = 0.32f))
            .pointerInput(onDone) { detectTapGestures { onDone() } }
            .padding(12.dp)
            .semantics { paneTitle = title },
    ) {
        // A tap beside a switch isn't one beside the card.
        PadCard(Modifier.pointerInput(Unit) { detectTapGestures {} }) {
            CardTitle(title)
            ChoiceLine(
                R.string.home_size_label, GamepadOptions.SIZES,
                listOf(R.string.home_size_small, R.string.home_size_medium, R.string.home_size_large),
                options.size,
            ) { onOptions(options.copy(size = it)) }
            if (overPicture) {
                ChoiceLine(
                    R.string.gamepad_visibility, GamepadOptions.VISIBILITIES,
                    listOf(R.string.gamepad_visibility_faint, R.string.gamepad_visibility_medium, R.string.gamepad_visibility_strong),
                    options.visibility,
                ) { onOptions(options.copy(visibility = it)) }
            }
            SwitchLine(stringResource(R.string.gamepad_vibration), null, options.vibration) { onOptions(options.copy(vibration = it)) }
            SwitchLine(stringResource(R.string.gamepad_partway), stringResource(R.string.gamepad_partway_hint), options.partway) {
                onOptions(options.copy(partway = it))
            }
            SwitchLine(stringResource(R.string.gamepad_rumble), stringResource(R.string.gamepad_rumble_hint), options.rumble) {
                onOptions(options.copy(rumble = it))
            }
            if (autoHide != null) SwitchLine(stringResource(R.string.settings_gamepad_auto_hide), null, autoHide, onAutoHide)
            FlowRow(
                Modifier.fillMaxWidth().padding(top = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(onClick = onCustomize) { Text(stringResource(R.string.desk_customize)) }
                OutlinedButton(onClick = onHideControls) { Text(stringResource(R.string.gamepad_hide_controls)) }
                OutlinedButton(onClick = onLeave) { Text(stringResource(R.string.gamepad_leave)) }
                Button(onClick = onDone) { Text(stringResource(R.string.action_done)) }
            }
        }
    }
}

/** One of three [values], each called by its name in [names]. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChoiceLine(@StringRes title: Int, values: List<Int>, names: List<Int>, picked: Int, onPick: (Int) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(stringResource(title), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
        SingleChoiceSegmentedButtonRow {
            values.forEachIndexed { i, value ->
                SegmentedButton(
                    selected = picked == value,
                    onClick = { onPick(value) },
                    shape = segmentShape(i, values.size),
                    icon = {},
                ) {
                    Text(stringResource(names[i]), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

@Composable
private fun SwitchLine(title: String, hint: String?, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(MaterialTheme.shapes.small)
            .toggleable(value = on, role = Role.Switch, onValueChange = onChange)
            .heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (hint != null) {
                Text(hint, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Switch(checked = on, onCheckedChange = null)
    }
}
