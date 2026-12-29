// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import app.nectarlink.android.R
import app.nectarlink.android.ui.deck.deckTileIcon
import app.nectarlink.android.ui.deck.isLiveHighlighted
import app.nectarlink.android.ui.deck.liveBadgeText
import app.nectarlink.android.ui.remote.ViewerButton
import app.nectarlink.android.ui.remote.rememberDictation
import app.nectarlink.core.DeckState

/** What the picture does in a way of its own, as one click where its pointer is: not to be held there. */
private val CLICKS_ON_PICTURE = setOf(Actions.LEFT_CLICK, "right_click", "task_view")

/** Whether a button with [act] can stay down on [board] of [pc]. */
internal fun canBeHeldOn(board: Board, act: Act, pc: PcAbilities): Boolean =
    PagesState.canBeHeld(act) && Actions.of(act)?.let(pc::inItsOwnWay) != true && (board == Board.ROWS || (act as? Act.Named)?.id !in CLICKS_ON_PICTURE)

/** The buttons of the PC's screen, ready to show in the bar or at the sides. */
internal class ScreenPageButtons(private val make: (PageButton) -> ViewerButton?, val presses: Presses?) {
    /** [button] as it shows now, or null while there's nothing for it to do here. */
    fun of(button: PageButton): ViewerButton? = make(button)

    /** The standard action [name], for the ⋮. */
    fun named(name: String): ViewerButton? = make(PageButton(name, Act.Named(name)))
}

/**
 * What the buttons of [page] are and do. [here] has the actions that mean something else on the picture,
 * by name; one that's only for the picture and isn't in it can't be used now. Deck buttons work while
 * [canPress] says so.
 */
@Composable
internal fun rememberScreenButtons(
    page: ControlPage?,
    stage: PageStage?,
    here: Map<String, ViewerButton>,
    deckState: DeckState?,
    canPress: () -> Boolean,
    session: Any?,
): ScreenPageButtons {
    if (page == null || stage == null) return ScreenPageButtons({ null }, null)
    val names = rememberActNames(stage)
    val dictation = if (page.buttons.any { it.act == Act.Named("dictate") }) {
        rememberDictation(stage.device.id, stage.core, stage.utteranceJoiner, stage.onStatus)
    } else {
        null
    }
    val presses = rememberPresses(
        page, stage, names,
        deck = rememberDeckPress(stage.device.id, stage.device.name, stage.core, stage.onStatus, session, canPress),
        onPhone = { what ->
            val name = Actions.all.firstOrNull { it.does == Does.OnPhone(what) }?.id
            if (what == PhoneAction.DICTATE) dictation?.toggle() else here[name]?.onClick?.invoke()
        },
    )
    ReportVolumeButtons(page, stage, presses)
    val buzz = rememberBuzz(page.buzz)
    val faces = ButtonFaces(LocalResources.current, names, stage.pc, stage.pages) { what ->
        if (what == PhoneAction.DICTATE) dictation?.listening?.takeIf { it } else null
    }
    val asItCame = PageKinds.untouched(page)
    // A Deck button says what it shows there too, such as the volume.
    val badges = page.buttons.mapNotNull { it.act as? Act.Deck }.distinct().associateWith { act ->
        val tile = stage.pc.deck?.get(act.tile)
        val badge = if (tile != null && deckState != null) liveBadgeText(tile, deckState) else null
        if (badge == null) null else stringResource(R.string.deck_tile_with_badge, names.title(act), badge)
    }
    return ScreenPageButtons(
        make = make@{ button ->
            val name = (button.act as? Act.Named)?.id
            val special = here[name]
            if (special != null) {
                val tap = {
                    buzz()
                    special.onClick()
                }
                return@make special.copy(id = button.id, label = button.name ?: special.label, onClick = tap)
            }
            if (name != null && (name == Actions.LEFT_CLICK || Actions.of(name)?.only == Surface.SCREEN)) return@make null
            val tile = (button.act as? Act.Deck)?.let { act -> stage.pc.deck?.get(act.tile)?.takeIf { act.pc == stage.pc.id && worksOnPages(it) } }
            // One that's gone from the Deck shows only while editing.
            if (button.act is Act.Deck && tile == null) return@make null
            val face = faces.of(button, presses.down, presses.waiting, asItCame)
            val touch = touchOf(button, presses, buzz, stage.onTurnOn)
            ViewerButton(
                id = button.id,
                label = face.label,
                description = badges[button.act] ?: face.description,
                icon = if (tile != null) deckTileIcon(tile, deckState) else face.icon.takeIf { it != 0 && button.name == null },
                selected = if (tile != null) deckState != null && isLiveHighlighted(tile, deckState) else face.on,
                enabled = tile == null || canPress(),
                faint = face.faint,
                onHold = touch.onHold,
                onClick = touch.onTap,
            )
        },
        presses = presses,
    )
}
