// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.widget.Toast
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.remote.UtteranceJoiner

/** What a page of Control PC works with: the PC, all the pages, and the screen around it. */
internal class PageStage(
    val device: Device,
    val core: Core,
    val pages: ControlPages,
    val sensitivity: Float,
    val utteranceJoiner: UtteranceJoiner,
    /** This page is the one that shows, and nobody edits it. */
    val active: Boolean,
    /** Whether the PC takes control now, as far as is known. */
    val access: Core.RemoteAccess,
    val onStatus: (Core.RemoteAccess) -> Unit,
    val onGoTo: (String) -> Unit,
    val onBusyChange: (Boolean) -> Unit,
    val onSwipeLockChange: (Boolean) -> Unit,
    /** What the phone's volume buttons do; null when they're the phone's. */
    val onVolumeButtons: (VolumeButtons?) -> Unit,
    /** A button that came turned off from a settings file was tapped. */
    val onTurnOn: (PageButton) -> Unit = {},
) {
    val pc: PcAbilities = PcAbilities.of(device)

    /** The page after [from] that shows, or the one before; round at the ends. */
    fun beside(from: ControlPage, later: Boolean): String {
        // From its place among all of them: a page that's hidden can be open too.
        val all = pages.pages
        val by = if (later) 1 else -1
        return generateSequence(all.indexOfFirst { it.id == from.id } + by) { it + by }
            .map { all[it.mod(all.size)] }.first { !it.hidden }.id
    }
}

@Composable
internal fun rememberActNames(stage: PageStage): ActNames {
    val resources = LocalResources.current
    return remember(resources, stage.pc, stage.pages) { ActNames(resources, stage.pc, stage.pages) }
}

/**
 * The [Presses] of [page]. Whatever is down is let go when the page isn't [PageStage.active], the link
 * drops, the window loses its focus, or the app is left.
 */
@Composable
internal fun rememberPresses(
    page: ControlPage,
    stage: PageStage,
    names: ActNames,
    deck: (String, (Boolean) -> Unit) -> Unit,
    onPhone: (PhoneAction) -> Unit,
): Presses {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val now by rememberUpdatedState(stage)
    val currentPage by rememberUpdatedState(page)
    val currentDeck by rememberUpdatedState(deck)
    val currentOnPhone by rememberUpdatedState(onPhone)
    val currentNames by rememberUpdatedState(names)
    val presses = remember(stage.core, stage.device.id, page.id) {
        val line = CorePressLine(
            core = stage.core,
            pcId = stage.device.id,
            onStatus = { now.onStatus(it) },
            onDeck = { tile, done -> currentDeck(tile, done) },
            onGoTo = { now.onGoTo(it) },
            onPhone = { what ->
                when (what) {
                    PhoneAction.NEXT_PAGE -> now.onGoTo(now.beside(currentPage, later = true))
                    PhoneAction.PREVIOUS_PAGE -> now.onGoTo(now.beside(currentPage, later = false))
                    else -> currentOnPhone(what)
                }
            },
            onRefused = { why -> Toast.makeText(context, currentNames.why(why), Toast.LENGTH_SHORT).show() },
        )
        Presses(line, scope, pc = { now.pc }, there = { now.device.online }, pages = { now.pages })
    }
    val focused = LocalWindowInfo.current.isWindowFocused
    val holds = stage.active && stage.device.online && focused
    LaunchedEffect(presses, holds) { if (!holds) presses.letGo() }
    // At once as the app is left: nothing is drawn any more, so no effect runs.
    val owner = LocalLifecycleOwner.current
    DisposableEffect(presses, owner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE || event == Lifecycle.Event.ON_STOP) presses.letGo()
        }
        owner.lifecycle.addObserver(observer)
        onDispose {
            owner.lifecycle.removeObserver(observer)
            presses.letGo()
        }
    }
    return presses
}
