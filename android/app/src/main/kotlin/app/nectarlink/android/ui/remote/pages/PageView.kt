// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.widget.Toast
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.home.ButtonLabel
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.remote.DictateState
import app.nectarlink.android.ui.remote.Dictation
import app.nectarlink.android.ui.remote.KeepAimingCard
import app.nectarlink.android.ui.remote.StatusBanner
import app.nectarlink.android.ui.remote.VoiceTypingBar
import app.nectarlink.android.ui.remote.dictationStatus
import app.nectarlink.android.ui.remote.rememberAirMouse
import app.nectarlink.android.ui.remote.rememberDictation

/** The Touchpad on its side: it takes the screen with its first row, until its button brings the rest. */
internal class PadOnly(
    /** Null where there's room for all of it anyway, and no button. */
    val now: Boolean?,
    val onChange: (Boolean) -> Unit,
)

/** A page of Control PC, apart from the PC's screen: its pad, its buttons, and the field for typing. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PageView(page: ControlPage, stage: PageStage, padOnly: PadOnly, modifier: Modifier = Modifier) {
    val pcId = stage.device.id
    val pcName = stage.device.name
    var showKeyboard by rememberSaveable { mutableStateOf(false) }
    // The pad drags, aims or points: a swipe there stays there.
    var padHeld by remember { mutableStateOf(false) }
    var dictating by remember { mutableStateOf(false) }
    val typed = remember { mutableStateOf(TextFieldValue("")) }
    val focusRequester = remember { FocusRequester() }
    val keyboardController = LocalSoftwareKeyboardController.current
    val imeVisible = WindowInsets.isImeVisible
    val names = rememberActNames(stage)

    val air = if (page.surface == Surface.AIR_MOUSE) {
        rememberAirMouse(pcId, stage.core, stage.sensitivity * page.pad.speed, stage.active)
    } else {
        null
    }
    val dictation = if (page.buttons.any { it.act == DICTATE }) {
        rememberDictation(pcId, stage.core, stage.utteranceJoiner, stage.onStatus, onActiveChange = { dictating = it })
    } else {
        null
    }
    // Only its bar has room for the words; a button alone says them as they come.
    if (dictation != null && page.rows.none { it.isWide && it.buttons[0].act == DICTATE }) SayWhyDictationStopped(dictation, pcName)

    val presses = rememberPresses(
        page, stage, names,
        deck = rememberDeckPress(pcId, pcName, stage.core, stage.onStatus),
        onPhone = { what ->
            when (what) {
                PhoneAction.KEYBOARD -> {
                    // Typing needs the keys and the field, so show them all.
                    if (padOnly.now == true) padOnly.onChange(false)
                    showKeyboard = !showKeyboard
                }
                PhoneAction.DICTATE -> dictation?.toggle()
                PhoneAction.KEEP_AIMING -> if (air != null && air.hasGyro) air.locked = !air.locked
                else -> Unit
            }
        },
    )

    ReportVolumeButtons(page, stage, presses)
    val buzz = rememberBuzz(page.buzz)

    LaunchedEffect(stage.core, pcId) {
        stage.core.typingLost.collect {
            if (it == pcId) {
                typed.value = TextFieldValue("")
                stage.utteranceJoiner.reset()
            }
        }
    }
    LaunchedEffect(stage.active) {
        if (!stage.active) {
            showKeyboard = false
            keyboardController?.hide()
        }
    }
    val holding = presses.down.isNotEmpty() || padHeld
    val busy = holding || showKeyboard || imeVisible || dictating || air?.locked == true
    LaunchedEffect(busy) { stage.onBusyChange(busy) }
    LaunchedEffect(holding) { stage.onSwipeLockChange(holding) }
    DisposableEffect(Unit) {
        onDispose {
            stage.onBusyChange(false)
            stage.onSwipeLockChange(false)
        }
    }
    LaunchedEffect(showKeyboard) {
        if (showKeyboard) {
            focusRequester.requestFocus()
            keyboardController?.show()
        } else {
            keyboardController?.hide()
        }
    }

    val asItCame = remember(page) { PageKinds.untouched(page) }
    val faces = ButtonFaces(LocalResources.current, names, stage.pc, stage.pages) { what ->
        when (what) {
            PhoneAction.KEEP_AIMING -> air?.locked == true
            PhoneAction.DICTATE -> dictation?.listening?.takeIf { it }
            else -> null
        }
    }
    fun apart(rows: List<ButtonRow>) = padOnly.now != null && rows.firstOrNull()?.isWide != false
    val rowView: @Composable (Int, ButtonRow, Boolean) -> Unit = { index, row, fills ->
        val act = row.buttons.singleOrNull()?.act
        when {
            row.isWide && act == DICTATE && dictation != null -> VoiceTypingBar(pcId, pcName, dictation)
            row.isWide && act == KEEP_AIMING && air != null -> KeepAimingCard(air)
            else -> PageRow(
                row, page.surface, fills,
                last = if (index == 0 && padOnly.now != null) ({ PadOnlyButton(padOnly) { showKeyboard = false } }) else null,
            ) { button, size ->
                PageButtonView(
                    face = faces.of(button, presses.down, presses.waiting, asItCame),
                    touch = touchOf(button, presses, buzz, stage.onTurnOn),
                    size = row.size,
                    modifier = size,
                )
            }
        }
    }
    val pad: @Composable (Modifier) -> Unit = { size ->
        PagePad(page, stage, presses, names, air, size, onHeldChange = { padHeld = it })
    }
    val field: @Composable () -> Unit = {
        TypingField(typed, pcId, pcName, stage.core, presses, stage.utteranceJoiner, focusRequester, stage.onStatus)
    }

    // Above the keyboard while it's open: apps are drawn edge to edge
    // (Android 15 and later), so the keyboard would cover the typing field.
    BoxWithConstraints(modifier = modifier.fillMaxWidth().imePadding()) {
        val room = maxHeight
        val besideWidth = minOf(BESIDE_WIDTH, maxWidth / 2)
        val alone = padOnly.now == true
        val layout = PageLayout.of(page, maxWidth.value.toInt(), maxHeight.value.toInt(), keyboard = imeVisible || showKeyboard, padOnly = alone)
        val showing = layout.rows.flatMapTo(HashSet()) { row -> row.buttons.map { it.id } }
        LaunchedEffect(presses, showing) { presses.keepOnly(showing) }
        // While typing, a strip of touchpad stays when there's room for it and the
        // field, so the pointer can move without closing the keyboard (#52).
        val padWhileTyping = imeVisible && page.surface == Surface.TOUCHPAD && maxHeight >= ROOM_FOR_PAD_WHILE_TYPING
        val hasPad = page.surface != Surface.NONE
        when {
            layout.beside -> Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                pad(Modifier.weight(1f).fillMaxHeight())
                Column(
                    Modifier.width(besideWidth).fillMaxHeight().verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.Bottom),
                ) {
                    PageRows(layout.rows) { index, row -> rowView(index, row, false) }
                }
            }
            !hasPad && !layout.scrolls && !imeVisible -> Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                layout.rows.forEachIndexed { index, row ->
                    // Each takes its share of the height.
                    Box(Modifier.weight(row.size.height.toFloat()), propagateMinConstraints = true) { rowView(index, row, true) }
                }
                if (showKeyboard) field()
            }
            else -> Column(
                modifier = Modifier.fillMaxWidth().then(if (alone) Modifier.padding(8.dp) else Modifier),
                verticalArrangement = Arrangement.spacedBy(if (alone) 6.dp else 10.dp),
            ) {
                if (air != null && !air.hasGyro) {
                    StatusBanner(
                        title = stringResource(R.string.remote_air_no_gyro_title),
                        text = stringResource(R.string.remote_air_no_gyro_text),
                    )
                }
                val padHere = hasPad && !imeVisible
                if (padHere && !page.pad.below) pad(Modifier.weight(1f).fillMaxWidth())
                if (apart(layout.rows)) Row { PadOnlyButton(padOnly) { showKeyboard = false } }
                if (layout.scrolls) {
                    val most = room - if (padHere) PAD_LEAST else 0.dp
                    PageRows(layout.rows, Modifier.heightIn(max = most).verticalScroll(rememberScrollState())) { index, row -> rowView(index, row, false) }
                } else if (!imeVisible && page.surface != Surface.TOUCHPAD) {
                    layout.rows.forEachIndexed { index, row -> rowView(index, row, false) }
                } else {
                    layout.rows.firstOrNull()?.let { rowView(0, it, false) }
                    // Scroll rather than squeeze the typing field when the keyboard is up.
                    val others = if (imeVisible) Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()) else Modifier
                    // On the Touchpad as it came their place is kept also when none fits.
                    val kept = asItCame && page.surface == Surface.TOUCHPAD && !alone
                    if (layout.rows.size > 1 || kept) PageRows(layout.rows.drop(1), others) { index, row -> rowView(index + 1, row, false) }
                }
                // The keyboard's own input row when toggled open.
                if (showKeyboard) field()
                // The strip sits right above the keyboard, under the field, where both thumbs reach it (#52).
                if (padWhileTyping) pad(Modifier.height(PAD_WHILE_TYPING).fillMaxWidth())
                if (padHere && page.pad.below) pad(Modifier.weight(1f).fillMaxWidth())
            }
        }
    }
}

/** The button that leaves the Touchpad alone on the screen, or brings the rest back. */
@Composable
private fun RowScope.PadOnlyButton(padOnly: PadOnly, onAlone: () -> Unit) {
    val alone = padOnly.now == true
    OutlinedButton(
        onClick = {
            if (!alone) onAlone()
            padOnly.onChange(!alone)
        },
        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
        modifier = Modifier.weight(1.1f).height(RowSize.SLIM.height.dp),
    ) {
        ButtonLabel(stringResource(if (alone) R.string.remote_more_controls else R.string.remote_touchpad_only))
    }
}

/** Says it in passing when dictation can't go on: its button has no room for that. */
@Composable
private fun SayWhyDictationStopped(dictation: Dictation, pcName: String) {
    val context = LocalContext.current
    val state = dictation.state
    val words = dictationStatus(state, pcName)
    LaunchedEffect(state) { if (state is DictateState.Error) Toast.makeText(context, words, Toast.LENGTH_LONG).show() }
}

private val DICTATE = Act.Named("dictate")
private val KEEP_AIMING = Act.Named("keep_aiming")

/** The touchpad strip while the keyboard is open. */
private val PAD_WHILE_TYPING = 96.dp

/**
 * Height above the keyboard that fits the strip, the buttons, the field and a row
 * of the keys below them, which scroll to make room.
 */
private val ROOM_FOR_PAD_WHILE_TYPING = 280.dp

/** The least height a pad keeps over buttons that scroll. */
private val PAD_LEAST = 120.dp

/** The width of the buttons beside a pad. */
internal val BESIDE_WIDTH = 384.dp
