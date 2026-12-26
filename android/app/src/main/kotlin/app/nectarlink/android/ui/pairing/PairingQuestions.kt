// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.pairing

import android.os.Build
import android.view.View
import android.view.Window
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogWindowProvider
import app.nectarlink.android.R
import app.nectarlink.android.core.PairingAsk
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.core.DeviceKind
import java.util.WeakHashMap
import kotlinx.coroutines.delay

/** How long a "yes" waits after its question appears, so a tap meant for what was there before can't answer it. */
internal const val ANSWER_DELAY_MS = 1_000L

/** False for the first [ANSWER_DELAY_MS] after [question] appears or changes. */
@Composable
internal fun rememberAnswerReady(question: Any?): Boolean {
    var ready by remember(question) { mutableStateOf(false) }
    LaunchedEffect(question) {
        delay(ANSWER_DELAY_MS)
        ready = true
    }
    return ready
}

/**
 * While shown, other apps' floating windows stay off this window: from Android 12 the
 * system hides them, and before that a touch that came through one isn't taken.
 */
@Composable
internal fun KeepUncovered() {
    val view = LocalView.current
    val activityWindow = LocalActivity.current?.window
    val dialogWindow = (view.parent as? DialogWindowProvider)?.window
    DisposableEffect(activityWindow, dialogWindow) {
        val windows = listOfNotNull(activityWindow, dialogWindow)
        windows.forEach { keepUncovered(it, true) }
        onDispose { windows.forEach { keepUncovered(it, false) } }
    }
}

/** How many questions each window shows now: one may come up before the last one is gone. */
private val uncovered = WeakHashMap<Window, Int>()

private fun keepUncovered(window: Window, shown: Boolean) {
    val count = (uncovered[window] ?: 0) + if (shown) 1 else -1
    uncovered[window] = count
    val on = count > 0
    val decor: View = window.decorView
    decor.filterTouchesWhenObscured = on
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) window.setHideOverlayWindows(on)
}

/** What a device of this kind may do here once paired. */
@Composable
internal fun pairedDeviceMeans(kind: DeviceKind): String = stringResource(
    if (isPhoneKind(kind)) R.string.pair_kind_phone else R.string.pair_kind_pc,
)

internal fun isPhoneKind(kind: DeviceKind): Boolean = kind == DeviceKind.PHONE || kind == DeviceKind.TABLET

/**
 * A pairing link opened from outside the app. The warning comes first and the
 * link's own name last and quoted: whoever made the link chose that name.
 */
@Composable
internal fun PairingLinkDialog(name: String?, onPair: () -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(stringResource(R.string.pair_link_ask_title)) },
        text = {
            KeepUncovered()
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.pair_link_ask_body))
                if (name != null) Text(stringResource(R.string.pair_link_ask_name, name))
            }
        },
        confirmButton = {
            val ready = rememberAnswerReady(Unit)
            TextButton(onClick = onPair, enabled = ready) { Text(stringResource(R.string.pair_link_confirm)) }
        },
        dismissButton = {
            TextButton(onClick = onCancel) { Text(stringResource(R.string.pair_link_cancel)) }
        },
    )
}

/** A device asks to pair by comparing codes while the user does something else here. */
@Composable
internal fun PairingAskCard(ask: PairingAsk, actions: PairingActions, modifier: Modifier = Modifier) {
    KeepUncovered()
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        modifier = modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Column(Modifier.padding(start = 16.dp, end = 8.dp, top = 14.dp, bottom = 8.dp)) {
            Text(
                stringResource(R.string.pair_ask_title, ask.name.ifEmpty { stringResource(R.string.pair_ask_unnamed) }),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.padding(end = 8.dp),
            )
            Row(
                modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(onClick = actions::ignoreAsk) { Text(stringResource(R.string.pair_ask_ignore)) }
                FilledTonalButton(onClick = actions::compareAsk) { Text(stringResource(R.string.pair_ask_compare)) }
            }
        }
    }
}
