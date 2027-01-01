// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import android.os.SystemClock
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.changedToDown
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.KeepScreenOn
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.remote.fitPicture
import app.nectarlink.android.ui.remote.typeLines
import app.nectarlink.android.ui.remote.typedOnPc
import app.nectarlink.android.ui.remote.typingDiff
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PhoneScreenEnd

/** The black around the picture stays dark in every theme, and what's on it light. */
private val OnBlack = Color(0xFFEBE1D9)
private val OnBlackSoft = Color(0xFFD5C3B5)
private val Control = Color(0xFF2E2924)

/** A phone's shape before its own is known. */
private const val PHONE_ASPECT = 9f / 20f

internal const val PICTURE_TAG = "phone_picture"

/**
 * Another phone's screen, [name]'s, as big as fits, with its buttons under it, or beside it where
 * the window is wider than tall. Before and after that, the one thing there is to know or do.
 * [touch]: it takes touches and keys; [several]: more than one finger at a time.
 */
@Composable
internal fun PhoneScreenView(
    name: String,
    /** Who sees this device's own screen, when that's what stands in the way. */
    seenBy: String,
    state: PhoneScreenSession.State,
    touch: Boolean,
    several: Boolean,
    picture: @Composable (Modifier, (Float) -> Unit) -> Unit,
    onInput: (MirrorInputEvent) -> Unit,
    onAskAgain: () -> Unit,
    onStopMine: () -> Unit,
    onClose: () -> Unit,
) {
    var aspect by remember { mutableFloatStateOf(PHONE_ASPECT) }
    val input by rememberUpdatedState(onInput)
    Box(Modifier.fillMaxSize().background(Color.Black).windowInsetsPadding(WindowInsets.safeDrawing).imePadding()) {
        if (state is PhoneScreenSession.State.Over) {
            Ended(if (state.why == PhoneScreenEnd.SEES_YOURS) seenBy else name, endText(state.why), onAskAgain, onStopMine, onClose)
            return@Box
        }
        KeepScreenOn(true)
        val live = state == PhoneScreenSession.State.Live
        var typing by rememberSaveable { mutableStateOf(false) }
        // The picture's surface is there while it's asked for: its first frame needs somewhere to go.
        Column(Modifier.fillMaxSize()) {
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                val controls: @Composable () -> Unit = {
                    if (live) Controls(touch, typing, onInput, onTyping = { typing = !typing }, onClose)
                }
                val shown: @Composable (Modifier) -> Unit = { place ->
                    Box(place, contentAlignment = Alignment.Center) {
                        val label = stringResource(R.string.see_screen_picture, name)
                        picture(
                            Modifier.fitPicture(aspect).testTag(PICTURE_TAG).semantics { contentDescription = label }
                                .viewerTouch(enabled = live && touch, several = several, onInput = { input(it) }),
                        ) { aspect = it }
                        if (live && !touch) ViewOnly(name, Modifier.align(Alignment.TopCenter).padding(12.dp))
                    }
                }
                if (maxWidth > maxHeight) {
                    Row(Modifier.fillMaxSize()) {
                        shown(Modifier.weight(1f).fillMaxHeight())
                        Column(
                            Modifier.width(76.dp).fillMaxHeight().verticalScroll(rememberScrollState()),
                            verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) { controls() }
                    }
                } else {
                    Column(Modifier.fillMaxSize()) {
                        shown(Modifier.weight(1f).fillMaxWidth())
                        Row(
                            Modifier.fillMaxWidth().height(60.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                            verticalAlignment = Alignment.CenterVertically,
                        ) { controls() }
                    }
                }
            }
            if (live && touch && typing) TypeBar(name, onInput)
        }
        if (!live) Waiting(name, onClose)
    }
}

/** Back, Home, Recents, Keyboard and Close; only Close on a phone that can't be touched. */
@Composable
private fun Controls(touch: Boolean, typing: Boolean, onInput: (MirrorInputEvent) -> Unit, onTyping: () -> Unit, onClose: () -> Unit) {
    if (touch) {
        ControlButton(NectarIcons.Back, stringResource(R.string.see_screen_back)) { onInput(MirrorInputEvent.Key("back")) }
        ControlButton(NectarIcons.Home, stringResource(R.string.see_screen_home)) { onInput(MirrorInputEvent.Key("home")) }
        ControlButton(R.drawable.ic_recents, stringResource(R.string.see_screen_recents)) { onInput(MirrorInputEvent.Key("recents")) }
        ControlButton(NectarIcons.forKeyboard(typing), stringResource(R.string.see_screen_keyboard), on = typing, onClick = onTyping)
    }
    ControlButton(NectarIcons.Close, stringResource(R.string.see_screen_close), onClick = onClose)
}

@Composable
private fun ControlButton(@DrawableRes icon: Int, label: String, on: Boolean? = null, onClick: () -> Unit) {
    FilledIconButton(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        colors = IconButtonDefaults.filledIconButtonColors(
            containerColor = if (on == true) MaterialTheme.colorScheme.primary else Control,
            contentColor = if (on == true) MaterialTheme.colorScheme.onPrimary else OnBlack,
        ),
        modifier = Modifier.size(48.dp).semantics {
            contentDescription = label
            if (on != null) selected = on
        },
    ) {
        Icon(painterResource(icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
    }
}

@Composable
private fun ViewOnly(name: String, modifier: Modifier) {
    Text(
        stringResource(R.string.see_screen_view_only, name),
        color = OnBlack,
        style = MaterialTheme.typography.bodySmall,
        textAlign = TextAlign.Center,
        modifier = modifier.clip(RoundedCornerShape(16.dp)).background(Color(0xE017130E)).padding(horizontal = 14.dp, vertical = 6.dp),
    )
}

/** Someone has to tap Allow on the other phone. */
@Composable
private fun Waiting(name: String, onClose: () -> Unit) {
    Message {
        if (LocalReducedMotion.current) {
            Icon(painterResource(NectarIcons.Pref.Phone), contentDescription = null, tint = OnBlack, modifier = Modifier.size(28.dp))
        } else {
            CircularProgressIndicator(Modifier.size(28.dp), color = OnBlack, strokeWidth = 3.dp)
        }
        Title(stringResource(R.string.see_screen_waiting, name))
        TextButton(onClick = onClose) { Text(stringResource(R.string.action_cancel), color = OnBlack) }
    }
}

@Composable
private fun Ended(name: String, end: EndText, onAskAgain: () -> Unit, onStopMine: () -> Unit, onClose: () -> Unit) {
    Message {
        Title(stringResource(end.title, name))
        end.text?.let {
            Text(stringResource(it, name), color = OnBlackSoft, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
        }
        when (end.then) {
            AfterEnd.ASK_AGAIN -> Button(onClick = onAskAgain) { Text(stringResource(R.string.see_screen_ask_again)) }
            AfterEnd.STOP_MINE -> Button(onClick = onStopMine) { Text(stringResource(R.string.see_screen_stop_mine)) }
            AfterEnd.CLOSE -> Unit
        }
        TextButton(onClick = onClose) { Text(stringResource(R.string.see_screen_close), color = OnBlack) }
    }
}

@Composable
private fun Title(text: String) {
    Text(
        text,
        color = OnBlack,
        style = MaterialTheme.typography.titleMedium,
        textAlign = TextAlign.Center,
        // TalkBack says it as it changes: nobody can see the other phone from here.
        modifier = Modifier.semantics {
            heading()
            liveRegion = LiveRegionMode.Polite
        },
    )
}

@Composable
private fun Message(content: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 320.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) { content() }
    }
}

/** Types on the shown phone: the field keeps what was typed so this keyboard can correct it, and each change goes over. */
@Composable
private fun TypeBar(name: String, onInput: (MirrorInputEvent) -> Unit) {
    var typed by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val hint = stringResource(R.string.see_screen_type, name)
    LaunchedEffect(Unit) { focus.requestFocus() }
    BasicTextField(
        value = typed,
        onValueChange = { new ->
            sendTyping(typed, new, onInput)
            // A long text isn't kept: what's typed next only needs what a keyboard may correct.
            typed = if (new.length > KEPT_CHARS) "" else new
        },
        singleLine = true,
        textStyle = MaterialTheme.typography.bodyLarge.copy(color = OnBlack),
        cursorBrush = SolidColor(OnBlack),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
        keyboardActions = KeyboardActions(onSend = {
            onInput(MirrorInputEvent.Key("enter"))
            typed = ""
        }),
        modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 8.dp).focusRequester(focus)
            .semantics { contentDescription = hint },
        decorationBox = { field ->
            Box(Modifier.clip(CircleShape).background(Control).padding(horizontal = 18.dp, vertical = 12.dp)) {
                if (typed.isEmpty()) Text(hint, color = OnBlackSoft, style = MaterialTheme.typography.bodyLarge, maxLines = 1)
                field()
            }
        },
    )
}

private const val KEPT_CHARS = 200

/** What changed from [old] to [new] in the field, as keys and text for the shown phone. */
internal fun sendTyping(old: String, new: String, onInput: (MirrorInputEvent) -> Unit) {
    val diff = typingDiff(typedOnPc(old), typedOnPc(new))
    repeat(diff.backspaces) { onInput(MirrorInputEvent.Key("backspace")) }
    typeLines(diff.added, type = { onInput(MirrorInputEvent.Text(it)) }, enter = { onInput(MirrorInputEvent.Key("enter")) })
}

/** Every finger on the picture, where it is on the other phone's screen. */
private fun Modifier.viewerTouch(enabled: Boolean, several: Boolean, onInput: (MirrorInputEvent) -> Unit): Modifier {
    if (!enabled) return this
    return pointerInput(several) {
        val fingers = ViewerFingers(several) { phase, finger, x, y -> onInput(MirrorInputEvent.Touch(phase, x, y, finger.toUByte())) }
        fun across(x: Float) = (x / size.width.coerceAtLeast(1)).coerceIn(0f, 1f)
        fun along(y: Float) = (y / size.height.coerceAtLeast(1)).coerceIn(0f, 1f)
        awaitEachGesture {
            try {
                do {
                    val event = if (fingers.waiting) {
                        // A finger that stops still says where it stopped.
                        try {
                            withTimeout(ViewerFingers.MOVE_GAP_MS) { awaitPointerEvent() }
                        } catch (_: PointerEventTimeoutCancellationException) {
                            null
                        }
                    } else {
                        awaitPointerEvent()
                    }
                    event?.changes?.forEach { change ->
                        val (x, y) = across(change.position.x) to along(change.position.y)
                        when {
                            change.changedToDown() -> fingers.down(change.id.value, x, y)
                            change.changedToUp() -> fingers.up(change.id.value, x, y)
                            else -> fingers.move(change.id.value, x, y)
                        }
                        change.consume()
                    }
                    fingers.tick(SystemClock.uptimeMillis())
                } while (event == null || event.changes.any { it.pressed })
            } finally {
                fingers.liftAll()
            }
        }
    }
}
