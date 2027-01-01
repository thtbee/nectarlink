// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.remote.TypingDiff
import app.nectarlink.android.ui.remote.UtteranceJoiner
import app.nectarlink.android.ui.remote.typeLines
import app.nectarlink.android.ui.remote.typedOnPc
import app.nectarlink.android.ui.remote.typingDiff

/**
 * The field that types on the PC. [typedState] is what's been typed since the last Enter: a real field,
 * so the keyboard keeps its page, autocorrects, and has something to delete. Ctrl and the like tapped
 * before ([Presses.waiting]) go with the next key.
 */
@Composable
internal fun TypingField(
    typedState: MutableState<TextFieldValue>,
    pcId: String,
    pcName: String,
    core: Core,
    presses: Presses,
    utteranceJoiner: UtteranceJoiner,
    focusRequester: FocusRequester,
    onStatus: (Core.RemoteAccess) -> Unit,
) {
    var typed by typedState
    val typePlaceholder = stringResource(R.string.remote_type_placeholder, pcName)
    fun mods() = Mod.entries.filter { it in presses.waiting }.map { it.wire }
    fun used() = presses.use(emptySet())
    // No IME_FLAG_NO_PERSONALIZED_LEARNING here: Gboard turns its voice typing off with it (#52).
    OutlinedTextField(
        value = typed,
        onValueChange = { next ->
            val diff = typingDiff(typedOnPc(typed.text), typedOnPc(next.text))
            if (mods().isNotEmpty() && diff.backspaces == 0 && diff.added.length == 1 &&
                diff.added[0].isLetterOrDigit()
            ) {
                // A shortcut (Ctrl+C...), not text: it stays out of the field.
                core.remoteKey(pcId, diff.added.lowercase(), mods(), onStatus)
                used()
                return@OutlinedTextField
            }
            repeat(diff.backspaces) { i ->
                core.remoteKey(pcId, "backspace", if (i == 0) mods() else emptyList(), onStatus)
            }
            // The field takes line breaks: from a paste, "new line" said to the
            // keyboard, or a real keyboard's Enter.
            val enterMods = if (diff == TypingDiff(0, "\n")) mods() else emptyList()
            typeLines(
                diff.added,
                type = { line -> core.remoteText(pcId, line, onStatus = onStatus) },
                enter = { core.remoteKey(pcId, "enter", enterMods, onStatus) },
            )
            // What's dictated next doesn't start with a space.
            if (diff.added.endsWith('\n')) utteranceJoiner.reset()
            if (diff.backspaces > 0 || diff.added.isNotEmpty()) used()
            // The cursor and selection here are free to move: an edit anywhere
            // goes over as Backspaces from the end, then what follows it again.
            typed = next
        },
        placeholder = { Text(typePlaceholder) },
        maxLines = 4,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
        keyboardActions = KeyboardActions(
            onSend = {
                core.remoteKey(pcId, "enter", mods(), onStatus)
                used()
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
                    core.remoteKey(pcId, "backspace", mods(), onStatus)
                    used()
                    true
                } else {
                    false
                }
            }
            .semantics { contentDescription = typePlaceholder },
    )
}
