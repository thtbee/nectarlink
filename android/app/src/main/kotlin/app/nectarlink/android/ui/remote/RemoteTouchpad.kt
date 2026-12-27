// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.home.ButtonLabel
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.kit.OutlinedButton
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/** From this text size a row of buttons with words on them doesn't fit on one line. */
internal const val WRAP_FROM_SCALE = 1.3f

/** How far one of TalkBack's actions moves the PC's pointer, in the PC's own pixels. */
internal const val POINTER_STEP = 60f

/**
 * The pad for TalkBack and switch access, which keep swipes and taps to themselves: activating
 * it clicks, a long press right-clicks, and its actions move the pointer a step at a time.
 * Scrolling is on the strip beside it.
 */
@Composable
internal fun touchpadActions(onButton: (String) -> Unit, onMove: (dx: Float, dy: Float) -> Unit): Modifier {
    val pad = stringResource(R.string.remote_mode_touchpad)
    val leftClick = stringResource(R.string.pc_mirror_left_click)
    val rightClick = stringResource(R.string.pc_mirror_right_click)
    val moves = listOf(
        stringResource(R.string.remote_pointer_left) to Offset(-POINTER_STEP, 0f),
        stringResource(R.string.remote_pointer_right) to Offset(POINTER_STEP, 0f),
        stringResource(R.string.remote_pointer_up) to Offset(0f, -POINTER_STEP),
        stringResource(R.string.remote_pointer_down) to Offset(0f, POINTER_STEP),
    )
    return Modifier.semantics {
        contentDescription = pad
        onClick(leftClick) {
            onButton("left")
            true
        }
        onLongClick(rightClick) {
            onButton("right")
            true
        }
        customActions = moves.map { (label, step) ->
            CustomAccessibilityAction(label) {
                onMove(step.x, step.y)
                true
            }
        }
    }
}

/** The touchpad surface: moves, clicks, drags and scrolls the PC pointer. */
@Composable
internal fun TouchpadSurface(
    pcId: String,
    core: Core,
    sensitivity: Float,
    onStatus: (Core.RemoteAccess) -> Unit,
    modifier: Modifier = Modifier,
    onDraggingChange: (Boolean) -> Unit = {},
) {
    var dragging by remember { mutableStateOf(false) }
    LaunchedEffect(dragging) { onDraggingChange(dragging) }
    DisposableEffect(Unit) { onDispose { onDraggingChange(false) } }
    var touchPoint by remember { mutableStateOf<Offset?>(null) }
    val initialGestures = remember(core, pcId) {
        core.state.value.device(pcId)?.has("input.gestures") == true
    }
    val gestures by remember(core, pcId) {
        core.state
            .map { it.device(pcId)?.has("input.gestures") == true }
            .distinctUntilChanged()
    }.collectAsStateWithLifecycle(initialGestures)
    val primaryColor = MaterialTheme.colorScheme.primary
    val outlineColor = MaterialTheme.colorScheme.outlineVariant
    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        // The magnifier's pill sits over the pad's corner as a sibling, so its
        // taps never reach the PC as clicks.
        Box(Modifier.weight(1f).fillMaxHeight()) {
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                border = BorderStroke(
                    width = if (dragging) 2.dp else 1.dp,
                    color = if (dragging) primaryColor else outlineColor,
                ),
                modifier = Modifier
                    .fillMaxSize()
                    .then(
                        touchpadActions(
                            onButton = { core.remoteButton(pcId, it, "click", onStatus) },
                            onMove = { dx, dy -> core.remoteMove(pcId, dx, dy) },
                        ),
                    )
                    .pointerInput(pcId, sensitivity, gestures) {
                        touchpadGestures(
                            pcId = pcId,
                            core = core,
                            sensitivity = sensitivity,
                            onStatus = onStatus,
                            onTouch = { touchPoint = it },
                            onDragging = { dragging = it },
                            gestures = gestures,
                        )
                    },
            ) {
                Box(Modifier.fillMaxSize()) {
                    Canvas(Modifier.fillMaxSize()) {
                        touchPoint?.let { pt ->
                            drawCircle(
                                color = primaryColor.copy(alpha = 0.22f),
                                radius = 28.dp.toPx(),
                                center = pt,
                            )
                            drawCircle(
                                color = primaryColor.copy(alpha = 0.65f),
                                radius = 6.dp.toPx(),
                                center = pt,
                            )
                        }
                    }
                    Text(
                        stringResource(R.string.remote_touchpad_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .padding(horizontal = 20.dp, vertical = 14.dp),
                    )
                }
            }
            MagnifierControls(
                pcId = pcId,
                core = core,
                onStatus = onStatus,
                modifier = Modifier.align(Alignment.TopEnd).padding(8.dp),
            )
        }
        ScrollWheelStrip(
            pcId = pcId,
            core = core,
            modifier = Modifier.fillMaxHeight().width(34.dp),
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TouchpadView(
    pcId: String,
    pcName: String,
    core: Core,
    sensitivity: Float,
    utteranceJoiner: UtteranceJoiner,
    onStatus: (Core.RemoteAccess) -> Unit,
    canBeTouchpadOnly: Boolean,
    touchpadOnly: Boolean,
    onTouchpadOnly: (Boolean) -> Unit,
    pageActive: Boolean = true,
    onBusyChange: (Boolean) -> Unit = {},
    onSwipeLockChange: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    var showKeyboard by rememberSaveable { mutableStateOf(false) }
    var dragging by remember { mutableStateOf(false) }
    var dictating by remember { mutableStateOf(false) }
    // What's been typed since the last Enter: a real field, so the keyboard
    // keeps its page, autocorrects, and has something to delete.
    var typed by remember { mutableStateOf(TextFieldValue("")) }
    val activeMods = remember { mutableStateListOf<String>() }

    LaunchedEffect(core, pcId) {
        core.typingLost.collect {
            if (it == pcId) {
                typed = TextFieldValue("")
                utteranceJoiner.reset()
            }
        }
    }

    val focusRequester = remember { FocusRequester() }
    val keyboardController = LocalSoftwareKeyboardController.current
    val imeVisible = WindowInsets.isImeVisible

    LaunchedEffect(pageActive) {
        if (!pageActive) {
            showKeyboard = false
            keyboardController?.hide()
        }
    }
    LaunchedEffect(dragging, showKeyboard, imeVisible, dictating) {
        onBusyChange(dragging || showKeyboard || imeVisible || dictating)
    }
    LaunchedEffect(dragging) { onSwipeLockChange(dragging) }
    DisposableEffect(Unit) {
        onDispose {
            onBusyChange(false)
            onSwipeLockChange(false)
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

    // Above the keyboard while it's open: apps are drawn edge to edge
    // (Android 15 and later), so the keyboard would cover the typing field.
    BoxWithConstraints(modifier = modifier.fillMaxWidth().imePadding()) {
        // While typing, a strip of touchpad stays when there's room for it and the
        // field, so the pointer can move without closing the keyboard (#52).
        val padWhileTyping = maxHeight >= ROOM_FOR_PAD_WHILE_TYPING
        // Short of room (sideways, or in a small window), the pad stays usable and the rows
        // under it go, the keys first; Keyboard brings them back.
        val typing = imeVisible || showKeyboard
        val roomForKeys = typing || maxHeight >= ROOM_FOR_KEYS
        val roomForVoice = typing || maxHeight >= ROOM_FOR_VOICE
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .then(if (touchpadOnly) Modifier.padding(8.dp) else Modifier),
            verticalArrangement = Arrangement.spacedBy(if (touchpadOnly) 6.dp else 10.dp),
        ) {
            if (!imeVisible) {
                TouchpadSurface(
                    pcId = pcId,
                    core = core,
                    sensitivity = sensitivity,
                    onStatus = onStatus,
                    onDraggingChange = { dragging = it },
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                )
            }

            // Mouse buttons + Keyboard toggle row. Left to right in every language,
            // like the mouse's own buttons. Large text puts the last two on a line of their own.
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.Absolute.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
                maxItemsInEachRow = if (LocalDensity.current.fontScale >= WRAP_FROM_SCALE) 3 else Int.MAX_VALUE,
            ) {
                FilledTonalButton(
                    onClick = { core.remoteButton(pcId, "left", "click", onStatus) },
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 6.dp),
                    modifier = Modifier.weight(0.88f).height(46.dp),
                ) {
                    ButtonLabel(stringResource(R.string.remote_left_click))
                }
                OutlinedButton(
                    onClick = { core.remoteButton(pcId, "middle", "click", onStatus) },
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 6.dp),
                    modifier = Modifier.weight(1.04f).height(46.dp),
                ) {
                    ButtonLabel(stringResource(R.string.remote_middle_click))
                }
                FilledTonalButton(
                    onClick = { core.remoteButton(pcId, "right", "click", onStatus) },
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 6.dp),
                    modifier = Modifier.weight(0.94f).height(46.dp),
                ) {
                    ButtonLabel(stringResource(R.string.remote_right_click))
                }
                Button(
                    onClick = {
                        // Typing needs the keys and the field, so show them all.
                        if (touchpadOnly) onTouchpadOnly(false)
                        showKeyboard = !showKeyboard
                    },
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
                    modifier = Modifier.weight(1.26f).height(46.dp),
                ) {
                    ButtonLabel(stringResource(R.string.remote_keyboard))
                }
                if (canBeTouchpadOnly) {
                    OutlinedButton(
                        onClick = {
                            if (!touchpadOnly) showKeyboard = false
                            onTouchpadOnly(!touchpadOnly)
                        },
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
                        modifier = Modifier.weight(1.1f).height(46.dp),
                    ) {
                        ButtonLabel(stringResource(if (touchpadOnly) R.string.remote_more_controls else R.string.remote_touchpad_only))
                    }
                }
            }

            if (touchpadOnly) return@Column

            // Scroll rather than squeeze the typing field when the keyboard is up.
            Column(
                modifier = if (imeVisible) Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()) else Modifier,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                // Voice typing bar (Dictate button: hold to talk, or tap to start/stop)
                if (roomForVoice) VoiceTypingBar(
                    pcId = pcId,
                    pcName = pcName,
                    core = core,
                    utteranceJoiner = utteranceJoiner,
                    onStatus = onStatus,
                    onActiveChange = { dictating = it },
                )

                // Special keys & modifiers bar (always accessible in Touchpad mode)
                if (roomForKeys) SpecialKeysBar(
                    activeMods = activeMods,
                    showExtraKeys = showKeyboard,
                    onToggleMod = { mod ->
                        if (mod in activeMods) activeMods.remove(mod) else activeMods.add(mod)
                    },
                    onKey = { key, forceMods ->
                        val mods = forceMods ?: activeMods.toList()
                        core.remoteKey(pcId, key, mods, onStatus)
                        if (forceMods == null) activeMods.clear()
                    },
                )
            }

            // Soft keyboard input row when toggled open
            if (showKeyboard) {
                val typePlaceholder = stringResource(R.string.remote_type_placeholder, pcName)
                // No IME_FLAG_NO_PERSONALIZED_LEARNING here: Gboard turns its voice typing off with it (#52).
                OutlinedTextField(
                    value = typed,
                    onValueChange = { next ->
                        val diff = typingDiff(typedOnPc(typed.text), typedOnPc(next.text))
                        if (activeMods.isNotEmpty() && diff.backspaces == 0 && diff.added.length == 1 &&
                            diff.added[0].isLetterOrDigit()
                        ) {
                            // A shortcut (Ctrl+C...), not text: it stays out of the field.
                            core.remoteKey(pcId, diff.added.lowercase(), activeMods.toList(), onStatus)
                            activeMods.clear()
                            return@OutlinedTextField
                        }
                        repeat(diff.backspaces) { i ->
                            core.remoteKey(pcId, "backspace", if (i == 0) activeMods.toList() else emptyList(), onStatus)
                        }
                        // The field takes line breaks: from a paste, "new line" said to the
                        // keyboard, or a real keyboard's Enter.
                        val enterMods = if (diff == TypingDiff(0, "\n")) activeMods.toList() else emptyList()
                        typeLines(
                            diff.added,
                            type = { line -> core.remoteText(pcId, line, onStatus = onStatus) },
                            enter = { core.remoteKey(pcId, "enter", enterMods, onStatus) },
                        )
                        // What's dictated next doesn't start with a space.
                        if (diff.added.endsWith('\n')) utteranceJoiner.reset()
                        if (diff.backspaces > 0 || diff.added.isNotEmpty()) activeMods.clear()
                        // The cursor and selection here are free to move: an edit anywhere
                        // goes over as Backspaces from the end, then what follows it again.
                        typed = next
                    },
                    placeholder = { Text(typePlaceholder) },
                    maxLines = 4,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(
                        onSend = {
                            core.remoteKey(pcId, "enter", activeMods.toList(), onStatus)
                            activeMods.clear()
                            typed = TextFieldValue("")
                            // A new line: what's said next doesn't start with a space.
                            utteranceJoiner.reset()
                        },
                    ),
                    modifier = Modifier
                        .fillMaxWidth()
                        .focusRequester(focusRequester)
                        // Backspace with nothing typed here still deletes on the PC.
                        .onPreviewKeyEvent { event ->
                            if (event.type == KeyEventType.KeyDown && event.key == Key.Backspace && typed.text.isEmpty()) {
                                core.remoteKey(pcId, "backspace", activeMods.toList(), onStatus)
                                activeMods.clear()
                                true
                            } else {
                                false
                            }
                        }
                        .semantics { contentDescription = typePlaceholder },
                )
            }

            // While typing, the strip sits right above the keyboard, under the
            // field, where both thumbs reach it (#52).
            if (imeVisible && padWhileTyping) {
                TouchpadSurface(
                    pcId = pcId,
                    core = core,
                    sensitivity = sensitivity,
                    onStatus = onStatus,
                    onDraggingChange = { dragging = it },
                    modifier = Modifier.height(PAD_WHILE_TYPING).fillMaxWidth(),
                )
            }
        }
    }
}

/** The touchpad strip while the keyboard is open. */
private val PAD_WHILE_TYPING = 96.dp

/**
 * Height above the keyboard that fits the strip, the buttons, the field and a row
 * of the keys below them, which scroll to make room.
 */
private val ROOM_FOR_PAD_WHILE_TYPING = 280.dp

/** Height that leaves the pad 160 dp beside the mouse buttons and Dictate, and with the keys as well. */
private val ROOM_FOR_VOICE = 300.dp
private val ROOM_FOR_KEYS = 410.dp

@Composable
private fun SpecialKeysBar(
    activeMods: List<String>,
    showExtraKeys: Boolean,
    onToggleMod: (String) -> Unit,
    onKey: (key: String, forceMods: List<String>?) -> Unit,
) {
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        // Modifier keys row: 4 equal columns that fit at every font scale without overflowing,
        // in the keyboard's own order in every language
        val mods = listOf(
            "ctrl" to stringResource(R.string.remote_key_ctrl),
            "alt" to stringResource(R.string.remote_key_alt),
            "shift" to stringResource(R.string.remote_key_shift),
            "win" to stringResource(R.string.remote_key_win),
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.Absolute.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for ((id, label) in mods) {
                val selected = id in activeMods
                Surface(
                    shape = MaterialTheme.shapes.small,
                    color = if (selected) {
                        MaterialTheme.colorScheme.secondaryContainer
                    } else {
                        MaterialTheme.colorScheme.surfaceContainer
                    },
                    contentColor = if (selected) {
                        MaterialTheme.colorScheme.onSecondaryContainer
                    } else {
                        MaterialTheme.colorScheme.onSurface
                    },
                    border = BorderStroke(
                        width = 1.dp,
                        color = if (selected) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.outlineVariant
                        },
                    ),
                    modifier = Modifier
                        .weight(1f)
                        .height(48.dp)
                        .semantics(mergeDescendants = true) {
                            role = Role.Switch
                            this.selected = selected
                            contentDescription = label
                        }
                        .clickable { onToggleMod(id) },
                ) {
                    Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 4.dp)) {
                        Text(
                            text = label,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }

        // Navigation & special keys row: 6 equal columns across the full width, in the
        // keyboard's own order (left arrow on the left) in every language
        val keys = listOf(
            RemoteNavKey("escape", stringResource(R.string.remote_key_esc), null, stringResource(R.string.remote_key_esc_desc)),
            RemoteNavKey("tab", stringResource(R.string.remote_key_tab), null, stringResource(R.string.remote_key_tab)),
            RemoteNavKey("left", null, NectarIcons.ArrowLeft, stringResource(R.string.remote_key_left_desc)),
            RemoteNavKey("up", null, NectarIcons.ArrowUp, stringResource(R.string.remote_key_up_desc)),
            RemoteNavKey("down", null, NectarIcons.ArrowDown, stringResource(R.string.remote_key_down_desc)),
            RemoteNavKey("right", null, NectarIcons.ArrowRight, stringResource(R.string.remote_key_right_desc)),
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.Absolute.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for (navKey in keys) {
                Surface(
                    shape = MaterialTheme.shapes.small,
                    color = MaterialTheme.colorScheme.surface,
                    contentColor = MaterialTheme.colorScheme.onSurface,
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                    modifier = Modifier
                        .weight(1f)
                        .height(48.dp)
                        .semantics(mergeDescendants = true) {
                            role = Role.Button
                            contentDescription = navKey.a11yLabel
                        }
                        .clickable(role = Role.Button) { onKey(navKey.key, null) },
                ) {
                    Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 2.dp)) {
                        if (navKey.iconRes != null) {
                            Icon(
                                painter = painterResource(navKey.iconRes),
                                contentDescription = null,
                                modifier = Modifier.size(NectarIconSize.Sm),
                            )
                        } else {
                            Text(
                                text = navKey.label.orEmpty(),
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }
        }

        if (showExtraKeys) {
            val extra = listOf(
                Triple("home", stringResource(R.string.remote_key_home), stringResource(R.string.remote_key_home)),
                Triple("end", stringResource(R.string.remote_key_end), stringResource(R.string.remote_key_end)),
                Triple("delete", stringResource(R.string.remote_key_del), stringResource(R.string.remote_key_del_desc)),
                Triple("copy", stringResource(R.string.remote_key_copy), stringResource(R.string.remote_key_copy)),
                Triple("paste", stringResource(R.string.remote_key_paste), stringResource(R.string.remote_key_paste)),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                for ((key, label, a11yLabel) in extra) {
                    val isShortcut = key == "copy" || key == "paste"
                    Surface(
                        shape = MaterialTheme.shapes.small,
                        color = MaterialTheme.colorScheme.surface,
                        contentColor = MaterialTheme.colorScheme.onSurface,
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                        modifier = Modifier
                            .weight(1f)
                            .height(48.dp)
                            .semantics(mergeDescendants = true) {
                                role = Role.Button
                                contentDescription = a11yLabel
                            }
                            .clickable(role = Role.Button) { onKey(key, if (isShortcut) emptyList() else null) },
                    ) {
                        Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 2.dp)) {
                            Text(
                                text = label,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }
    }
}

private data class RemoteNavKey(
    val key: String,
    val label: String?,
    val iconRes: Int?,
    val a11yLabel: String,
)

/** The screen density (xxhdpi) the touchpad speeds and scroll steps were tuned at. */
