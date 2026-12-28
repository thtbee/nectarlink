// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import app.nectarlink.android.R
import app.nectarlink.android.ui.kit.ConfirmDialog

/** Before a button from a settings file types a text or does several steps for the first time: all of what it does. */
@Composable
internal fun TurnOnQuestion(button: PageButton, names: ActNames, onTurnOn: () -> Unit, onDismiss: () -> Unit) = ConfirmDialog(
    title = stringResource(R.string.pages_turn_on_title, names.whole(button)),
    text = stringResource(R.string.pages_turn_on_text) + "\n\n" + names.inFull(button.act),
    confirm = stringResource(R.string.action_turn_on),
    onConfirm = onTurnOn,
    onDismiss = onDismiss,
)
