// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.remote.pages.Mod
import app.nectarlink.android.ui.remote.pages.Presses
import app.nectarlink.core.MirrorInputEvent

/**
 * The PC viewer's keys row: a text field whose letters reach the PC as
 * they're typed, with Enter and Backspace. A compact row in full screen,
 * a roomier one under the picture otherwise. [typedState] keeps what was
 * typed (the view clears it on a new source); nothing is sent unless
 * [canSendInput]. [keyboardFocusRequester] is how the view opens the keyboard on it. Ctrl and the
 * like tapped before ([Presses.waiting]) go with the next key, as in Control PC's own field.
 */
@Composable
internal fun PcMirrorKeysRow(
    typedState: MutableState<TextFieldValue>,
    pcId: String,
    pcName: String,
    core: Core,
    canSendInput: Boolean,
    isFullScreen: Boolean,
    keyboardFocusRequester: FocusRequester,
    presses: Presses?,
    onStatus: (Core.RemoteAccess) -> Unit,
) {
    var typed by typedState
    LaunchedEffect(core, pcId) {
        core.typingLost.collect { if (it == pcId) typedState.value = TextFieldValue("") }
    }
    val typePlaceholder = stringResource(R.string.remote_type_placeholder, pcName)
    val enterLabel = stringResource(R.string.pc_mirror_enter)
    val backspaceLabel = stringResource(R.string.pc_mirror_backspace)

    fun mods() = Mod.entries.filter { it in presses?.waiting.orEmpty() }.map { it.wire }

    /** Presses [name], with what waits for it. */
    fun key(name: String) {
        val mods = mods()
        if (mods.isEmpty()) return core.sendPcMirrorInput(pcId, MirrorInputEvent.Key(name))
        core.remoteKey(pcId, name, mods, onStatus)
        presses?.use(emptySet())
    }

    // Every letter reaches the PC as it's typed. The field keeps what was
    // typed so the keyboard can autocorrect; a correction goes over as
    // Backspaces and the new word.
    fun type(next: TextFieldValue) {
        if (!canSendInput) return
        val diff = typingDiff(typed.text, next.text)
        // A shortcut (Ctrl+C...), not text: it stays out of the field.
        if (mods().isNotEmpty() && diff.backspaces == 0 && diff.added.length == 1 && diff.added[0].isLetterOrDigit()) {
            return key(diff.added.lowercase())
        }
        repeat(diff.backspaces) { key("backspace") }
        if (diff.added.isNotEmpty()) {
            core.sendPcMirrorInput(pcId, MirrorInputEvent.Text(diff.added))
            presses?.use(emptySet())
        }
        typed = next
    }

    fun pressEnter() {
        if (!canSendInput) return
        key("enter")
        typed = TextFieldValue("")
    }

    fun pressBackspace() {
        if (!canSendInput) return
        val text = typed.text
        if (text.isEmpty()) {
            key("backspace")
        } else {
            // The last character goes from the field and the PC alike.
            val kept = text.substring(0, text.offsetByCodePoints(text.length, -1))
            type(TextFieldValue(kept, TextRange(kept.length)))
        }
    }

    if (isFullScreen) {
        // Compact full-screen keys row: 44 dp single-line field and 40 dp visual
        // Enter/Backspace icons inside 48 dp touch targets.
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(VIDEO_BACKDROP)
                .padding(horizontal = 8.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BasicTextField(
                value = typed,
                onValueChange = { type(it) },
                singleLine = true,
                textStyle = MaterialTheme.typography.bodyMedium.copy(color = Color.White),
                cursorBrush = SolidColor(Color.White),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { pressEnter() }),
                modifier = Modifier
                    .weight(1f)
                    .height(44.dp)
                    .focusRequester(keyboardFocusRequester)
                    .semantics { contentDescription = typePlaceholder },
                decorationBox = { innerTextField ->
                    Box(
                        contentAlignment = Alignment.CenterStart,
                        modifier = Modifier
                            .fillMaxSize()
                            .background(Color.White.copy(alpha = 0.08f), RoundedCornerShape(10.dp))
                            .border(1.dp, Color.White.copy(alpha = 0.30f), RoundedCornerShape(10.dp))
                            .padding(horizontal = 12.dp),
                    ) {
                        if (typed.text.isEmpty()) {
                            Text(
                                text = typePlaceholder,
                                style = MaterialTheme.typography.bodyMedium,
                                color = Color.White.copy(alpha = 0.55f),
                                maxLines = 1,
                            )
                        }
                        innerTextField()
                    }
                },
            )
            IconButton(
                onClick = { pressEnter() },
                modifier = Modifier
                    .size(48.dp)
                    .semantics { contentDescription = enterLabel },
            ) {
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .size(40.dp)
                        .background(
                            MaterialTheme.colorScheme.secondaryContainer,
                            RoundedCornerShape(10.dp),
                        ),
                ) {
                    Icon(
                        painter = painterResource(NectarIcons.KeyboardReturn),
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSecondaryContainer,
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
            IconButton(
                onClick = { pressBackspace() },
                modifier = Modifier
                    .size(48.dp)
                    .semantics { contentDescription = backspaceLabel },
            ) {
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .size(40.dp)
                        .background(Color.White.copy(alpha = 0.10f), RoundedCornerShape(10.dp))
                        .border(1.dp, Color.White.copy(alpha = 0.22f), RoundedCornerShape(10.dp)),
                ) {
                    Icon(
                        painter = painterResource(NectarIcons.Backspace),
                        contentDescription = null,
                        tint = Color.White,
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
        }
    } else {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = typed,
                onValueChange = { type(it) },
                placeholder = { Text(typePlaceholder) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { pressEnter() }),
                colors = OutlinedTextFieldDefaults.colors(),
                modifier = Modifier
                    .weight(1f)
                    .focusRequester(keyboardFocusRequester)
                    .semantics { contentDescription = typePlaceholder },
            )
            FilledTonalButton(
                onClick = { pressEnter() },
                modifier = Modifier.semantics { contentDescription = enterLabel },
            ) {
                Text(enterLabel)
            }
            OutlinedButton(
                onClick = { pressBackspace() },
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                modifier = Modifier.semantics { contentDescription = backspaceLabel },
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Backspace),
                    contentDescription = null,
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
        }
    }
}
