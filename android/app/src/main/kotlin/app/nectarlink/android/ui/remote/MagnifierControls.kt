// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.icons.NectarIcons
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/** What the Touchpad's zoom pill shows and does, apart from Compose (unit-tested). */
internal object MagnifierPill {
    /** The PC's capability for its screen magnifier (`docs/protocol/remote.md` §3.3). */
    const val FEATURE = "input.magnifier"

    enum class Shown {
        /** The PC doesn't offer a magnifier (an older app, a Mac, a Linux desktop without one). */
        Hidden,

        /** Zoom out, magnifier off, zoom in. */
        Controls,

        /** The PC offers it but said it can't zoom right now. */
        Unavailable,
    }

    fun shown(offered: Boolean, refused: Boolean): Shown = when {
        !offered -> Shown.Hidden
        refused -> Shown.Unavailable
        else -> Shown.Controls
    }

    /** Whether the PC's answer means it can't zoom: the pill says so instead of its buttons. */
    fun refuses(status: Core.RemoteAccess): Boolean = status == Core.RemoteAccess.Unsupported

    /** The magnifier steps, in the pill's order, left to right. */
    val steps = listOf("out", "off", "in")
}

/**
 * The PC's screen magnifier, in a small pill at the Touchpad's top corner: zoom out,
 * back to normal size, zoom in. The PC follows the pointer while zoomed, so moving on
 * the touchpad pans. Only while the PC offers it; a PC that answers it can't zoom
 * right now shows that, in place of the buttons. Remote input turned off on the PC,
 * or the PC gone, goes to [onStatus] like the rest of the remote.
 */
@Composable
internal fun MagnifierControls(
    pcId: String,
    core: Core,
    onStatus: (Core.RemoteAccess) -> Unit,
    modifier: Modifier = Modifier,
) {
    val initial = remember(core, pcId) { core.state.value.device(pcId)?.has(MagnifierPill.FEATURE) == true }
    val offered by remember(core, pcId) {
        core.state.map { it.device(pcId)?.has(MagnifierPill.FEATURE) == true }.distinctUntilChanged()
    }.collectAsStateWithLifecycle(initial)
    var refused by rememberSaveable(pcId) { mutableStateOf(false) }
    val shown = MagnifierPill.shown(offered, refused)
    val groupLabel = stringResource(R.string.remote_magnifier)

    AnimatedVisibility(
        visible = shown != MagnifierPill.Shown.Hidden,
        enter = fadeIn(tween(MOTION_MS)),
        exit = fadeOut(tween(MOTION_MS)),
        modifier = modifier,
    ) {
        Surface(
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainerHighest.copy(alpha = 0.94f),
            tonalElevation = 1.dp,
            modifier = Modifier.semantics { contentDescription = groupLabel },
        ) {
            AnimatedContent(
                targetState = shown,
                transitionSpec = { fadeIn(tween(MOTION_MS)) togetherWith fadeOut(tween(MOTION_MS)) },
                label = "magnifier",
            ) { state ->
                if (state == MagnifierPill.Shown.Unavailable) {
                    Text(
                        stringResource(R.string.remote_magnifier_unavailable),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.widthIn(max = 200.dp).padding(horizontal = 14.dp, vertical = 9.dp),
                    )
                } else {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        for (step in MagnifierPill.steps) {
                            val (icon, label) = when (step) {
                                "out" -> NectarIcons.ZoomOut to R.string.remote_zoom_out
                                "off" -> NectarIcons.MagnifierOff to R.string.remote_magnifier_off
                                else -> NectarIcons.ZoomIn to R.string.remote_zoom_in
                            }
                            IconButton(
                                onClick = {
                                    core.remoteMagnify(pcId, step) { status ->
                                        if (MagnifierPill.refuses(status)) refused = true else onStatus(status)
                                    }
                                },
                                modifier = Modifier.size(40.dp),
                            ) {
                                Icon(
                                    painterResource(icon),
                                    contentDescription = stringResource(label),
                                    tint = MaterialTheme.colorScheme.onSurface,
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

/** Light, quick fades: the pill appears and changes without drawing the eye. */
private const val MOTION_MS = 180
