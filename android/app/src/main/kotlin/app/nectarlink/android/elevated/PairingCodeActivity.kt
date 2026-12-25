// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.finishOverlay
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.theme.NectarlinkTheme

/**
 * The pairing code typed in NectarLink itself, for phones whose notification
 * shows no reply field for it (MIUI 13 on a Xiaomi Pad 5, #669). Wireless
 * debugging drops its code once Settings is covered, so this opens beside
 * Settings where Android can (split screen on a tablet), and offers to open
 * Settings beside it.
 */
class PairingCodeActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val preferences = Preferences(this)
        setContent {
            val appearance by preferences.appearance.collectAsStateWithLifecycle()
            val state by Elevated.state.collectAsStateWithLifecycle()
            var typed by rememberSaveable { mutableStateOf("") }
            var message by remember { mutableStateOf<Int?>(null) }
            // Not kept across a rotation: Elevated's Starting state keeps the button off then.
            var pairing by remember { mutableStateOf(false) }
            val busy = pairing || state == Elevated.State.Starting
            val code = PairingCode.parse(typed)
            val pair = {
                if (code != null && !busy) {
                    pairing = true
                    message = R.string.elevated_pairing
                    // On the app's scope: the pairing carries on if this goes away.
                    PairingNotification.pair(this, code) { why ->
                        runOnUiThread {
                            if (why == null) {
                                finishOverlay()
                            } else {
                                message = why
                                pairing = false
                            }
                        }
                    }
                }
            }
            NectarlinkTheme(appearance = appearance) {
                Dialog(onDismissRequest = ::finishOverlay) {
                    Surface(
                        shape = RoundedCornerShape(28.dp),
                        color = MaterialTheme.colorScheme.surfaceContainerHigh,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(Modifier.padding(24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text(stringResource(R.string.elevated_pair_title), style = MaterialTheme.typography.titleLarge)
                            Text(
                                stringResource(R.string.elevated_pair_beside),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            OutlinedTextField(
                                value = typed,
                                onValueChange = { typed = it.take(MAX_TYPED) },
                                label = { Text(stringResource(R.string.elevated_pair_hint)) },
                                singleLine = true,
                                enabled = !busy,
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
                                keyboardActions = KeyboardActions(onDone = { pair() }),
                                modifier = Modifier.fillMaxWidth(),
                            )
                            val shown = message ?: if (state == Elevated.State.Running) R.string.elevated_running else null
                            shown?.let {
                                Text(
                                    stringResource(it),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                TextButton(onClick = { openSettingsBeside(this@PairingCodeActivity) }) {
                                    Text(stringResource(R.string.elevated_pair_open_beside))
                                }
                                Button(onClick = pair, enabled = code != null && !busy) {
                                    Text(stringResource(R.string.elevated_pair_button))
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    companion object {
        /** More than any code with spaces or dashes in it. */
        private const val MAX_TYPED = 16

        /** Opens this beside what's on screen, where Android can split it. */
        private const val BESIDE = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_LAUNCH_ADJACENT
        internal const val LAUNCH_FLAGS = BESIDE or Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS

        fun intent(context: Context): Intent = Intent(context, PairingCodeActivity::class.java).addFlags(LAUNCH_FLAGS)

        /** What a notification's Type the code opens. */
        fun pendingIntent(context: Context, requestCode: Int): PendingIntent = PendingIntent.getActivity(
            context, requestCode, intent(context),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        /** Developer options, beside this on a tablet, to open Pair device with pairing code. */
        private fun openSettingsBeside(context: Context) {
            val developer = Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS).addFlags(BESIDE)
            if (runCatching { context.startActivity(developer) }.isFailure) {
                runCatching { context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(BESIDE)) }
            }
        }
    }
}

/** A wireless debugging pairing code as typed: six digits, give or take spaces and dashes. */
internal object PairingCode {
    const val LENGTH = 6

    /**
     * The code in [typed], as ASCII digits, or null when it isn't six digits.
     * Digits of other scripts count (a keyboard may type them); anything that
     * isn't a digit, a space or a dash makes it not a code.
     */
    fun parse(typed: CharSequence?): String? {
        if (typed == null) return null
        val digits = StringBuilder(LENGTH)
        for (c in typed) {
            when {
                c.isDigit() -> digits.append(Character.digit(c, 10).takeIf { it >= 0 } ?: return null)
                c.isWhitespace() || c == '-' -> Unit
                else -> return null
            }
        }
        return digits.toString().takeIf { it.length == LENGTH }
    }
}
