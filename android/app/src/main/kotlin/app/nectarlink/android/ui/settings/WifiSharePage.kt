// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.pairing.QrScanner
import app.nectarlink.android.wifi.WIFI_SHARE_FEATURE
import app.nectarlink.android.wifi.WIFI_SHARE_TOGGLE
import app.nectarlink.android.wifi.WifiSend
import app.nectarlink.android.wifi.WifiSharing
import app.nectarlink.android.wifi.apart
import app.nectarlink.core.WifiNetwork
import app.nectarlink.core.WifiNetworkProblem
import app.nectarlink.core.WifiOfferFailure
import app.nectarlink.core.WifiOutcome
import app.nectarlink.core.WifiShareEnd
import app.nectarlink.core.isWifiQr
import app.nectarlink.core.wifiFromQr
import app.nectarlink.core.wifiTyped

/** Why this phone can't share a network with [device] now, or null when it can. */
@Composable
internal fun wifiShareBlocked(device: Device): String? = when {
    !device.online -> stringResource(R.string.wifi_connect_first, device.name)
    WIFI_SHARE_TOGGLE in device.accessOff -> stringResource(R.string.wifi_off_here)
    !device.has(WIFI_SHARE_FEATURE) -> stringResource(R.string.wifi_update_pc, device.name)
    else -> null
}

/**
 * Gives [device] one Wi-Fi network (#1781): its QR code scanned, or its name and password
 * typed, since Android keeps saved passwords from apps. The PC asks its user, and this page
 * says how it ended. Nothing typed here outlives the page, and it can't be captured.
 */
@Composable
internal fun WifiSharePage(device: Device) {
    val context = LocalContext.current
    val core = remember(context) { (context.applicationContext as NectarlinkApplication).core }
    val sends by WifiSharing.sends.collectAsStateWithLifecycle()
    KeepOffScreenshots()
    WifiShareContent(
        device = device,
        send = sends[device.id],
        onShare = { core.offerWifi(device.id, it) },
        onDone = { core.closeWifi(device.id) },
    )
}

/** The page itself: picking a network, agreeing, or where [send] stands. */
@Composable
internal fun WifiShareContent(device: Device, send: WifiSend?, onShare: (WifiNetwork) -> Unit, onDone: () -> Unit) {
    val name = apart(device.name)
    if (send != null) {
        SettingsGroup(null) { BlockRow("wifi.send") { SendState(send, name, onDone) } }
        return
    }
    wifiShareBlocked(device)?.let { why ->
        PageNote(why)
        return
    }

    var scanning by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<WifiNetworkProblem?>(null) }
    var picked by remember { mutableStateOf<WifiNetwork?>(null) }
    picked?.let { network ->
        SettingsGroup(null) {
            BlockRow("wifi.confirm") {
                Heading(stringResource(R.string.wifi_share_title, apart(network.name), name))
                Body(stringResource(R.string.wifi_share_text, name))
                Buttons {
                    TextButton(onClick = { picked = null }) { Text(stringResource(R.string.action_cancel)) }
                    Button(onClick = { onShare(network) }) { Text(stringResource(R.string.wifi_share_button)) }
                }
            }
        }
        return
    }

    PageNote(stringResource(R.string.wifi_page_intro, name))
    SettingsGroup(stringResource(R.string.wifi_scan_group)) {
        BlockRow("wifi.scan") {
            Body(stringResource(R.string.wifi_scan_text))
            if (scanning) {
                QrScanner(
                    onLink = { text ->
                        scanning = false
                        try {
                            picked = wifiFromQr(text)
                            problem = null
                        } catch (e: WifiNetworkProblem) {
                            problem = e
                        }
                    },
                    accepts = ::isWifiQr,
                    modifier = Modifier
                        .fillMaxWidth()
                        .aspectRatio(1f)
                        .clip(MaterialTheme.shapes.extraLarge)
                        .background(MaterialTheme.colorScheme.surfaceContainerHigh),
                )
            }
            problem?.takeIf { it !is WifiNetworkProblem.Typed }?.let { Problem(stringResource(problemText(it))) }
            Buttons {
                FilledTonalButton(onClick = {
                    problem = null
                    scanning = !scanning
                }) { Text(stringResource(if (scanning) R.string.action_cancel else R.string.wifi_scan_button)) }
            }
        }
    }
    SettingsGroup(stringResource(R.string.wifi_type_group)) {
        BlockRow("wifi.type") {
            TypedNetwork(
                wrong = problem is WifiNetworkProblem.Typed,
                onShare = { typedName, password ->
                    try {
                        picked = wifiTyped(typedName, password)
                        problem = null
                    } catch (e: WifiNetworkProblem) {
                        problem = e
                    }
                },
            )
        }
    }
}

@Composable
private fun TypedNetwork(wrong: Boolean, onShare: (name: String, password: String) -> Unit) {
    // Not kept through a restart of the app: a password mustn't be saved with its state.
    var name by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var shown by remember { mutableStateOf(false) }
    // Hidden again once the app was left.
    LifecycleResumeEffect(Unit) { onPauseOrDispose { shown = false } }
    val ready = name.isNotBlank() && password.isNotEmpty()
    OutlinedTextField(
        value = name,
        onValueChange = { name = it },
        label = { Text(stringResource(R.string.wifi_name)) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Next),
        modifier = Modifier.fillMaxWidth(),
    )
    OutlinedTextField(
        value = password,
        onValueChange = { password = it },
        label = { Text(stringResource(R.string.wifi_password)) },
        singleLine = true,
        // Left to right in every language, as it's printed on a label.
        textStyle = LocalTextStyle.current.copy(textDirection = TextDirection.Ltr),
        visualTransformation = if (shown) VisualTransformation.None else PasswordVisualTransformation(),
        trailingIcon = {
            TextButton(onClick = { shown = !shown }) {
                Text(stringResource(if (shown) R.string.wifi_password_hide else R.string.wifi_password_show))
            }
        },
        keyboardOptions = KeyboardOptions(
            autoCorrectEnabled = false,
            keyboardType = KeyboardType.Password,
            imeAction = ImeAction.Done,
        ),
        keyboardActions = KeyboardActions(onDone = { if (ready) onShare(name, password) }),
        modifier = Modifier.fillMaxWidth(),
    )
    if (wrong) Problem(stringResource(R.string.wifi_typed_wrong))
    Buttons {
        Button(onClick = { onShare(name, password) }, enabled = ready) { Text(stringResource(R.string.wifi_share_button)) }
    }
}

/** Waiting for the PC's user, and what came of it. */
@Composable
private fun SendState(send: WifiSend, device: String, onDone: () -> Unit) {
    val network = apart(send.network)
    val waits = send is WifiSend.Offered
    val (title, text) = when (send) {
        is WifiSend.Offered ->
            stringResource(R.string.wifi_waiting_title, device) to stringResource(R.string.wifi_waiting_text)
        is WifiSend.Refused -> stringResource(R.string.wifi_not_sent) to stringResource(refusedText(send.why), device)
        is WifiSend.Ended -> endedText(send.end).let { (title, text) ->
            stringResource(title, device, network) to stringResource(text)
        }
    }
    Heading(title, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    Body(text)
    if (waits) CircularProgressIndicator(Modifier.align28())
    Buttons {
        if (waits) {
            TextButton(onClick = onDone) { Text(stringResource(R.string.action_cancel)) }
        } else {
            Button(onClick = onDone) { Text(stringResource(R.string.wifi_done)) }
        }
    }
}

/** The title and the line under it for how an offer ended; only what's known is claimed. */
internal fun endedText(end: WifiShareEnd): Pair<Int, Int> = when (end) {
    is WifiShareEnd.Answered -> when (end.outcome) {
        WifiOutcome.SAVED, WifiOutcome.JOINED -> R.string.wifi_end_saved to R.string.wifi_end_saved_text
        WifiOutcome.EXISTS -> R.string.wifi_end_exists to R.string.wifi_end_exists_text
        WifiOutcome.DECLINED -> R.string.wifi_end_declined to keptOrNot(end.given)
        WifiOutcome.FAILED -> R.string.wifi_end_failed to keptOrNot(end.given)
        WifiOutcome.SHOWN -> R.string.wifi_end_sent to R.string.wifi_end_sent_text
    }
    is WifiShareEnd.Unheard -> R.string.wifi_end_sent to R.string.wifi_end_sent_text
    is WifiShareEnd.NoAnswer -> R.string.wifi_end_no_answer to R.string.wifi_end_no_answer_text
    is WifiShareEnd.Closed -> R.string.wifi_end_closed to R.string.wifi_end_closed_text
}

/** The PC says it didn't save it, which this phone can't check once the password left. */
private fun keptOrNot(given: Boolean): Int = if (given) R.string.wifi_end_not_kept else R.string.wifi_end_closed_text

internal fun refusedText(why: WifiOfferFailure): Int = when (why) {
    is WifiOfferFailure.Offline -> R.string.wifi_connect_first
    is WifiOfferFailure.Off -> R.string.wifi_off_there
    is WifiOfferFailure.Busy -> R.string.wifi_busy
    is WifiOfferFailure.Unsupported -> R.string.wifi_update_pc
    is WifiOfferFailure.Failed -> R.string.wifi_not_reached
}

internal fun problemText(problem: WifiNetworkProblem): Int = when (problem) {
    is WifiNetworkProblem.NotWifi -> R.string.wifi_code_unreadable
    is WifiNetworkProblem.Typed -> R.string.wifi_typed_wrong
    is WifiNetworkProblem.Work -> R.string.wifi_work
    is WifiNetworkProblem.ByHand -> R.string.wifi_by_hand
    is WifiNetworkProblem.NoPassword -> R.string.wifi_no_password
}

@Composable
private fun Heading(text: String, modifier: Modifier = Modifier) =
    Text(text, style = MaterialTheme.typography.titleMedium, modifier = modifier.semantics { heading() })

@Composable
private fun Body(text: String) =
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
private fun Problem(text: String) = Text(
    text,
    style = MaterialTheme.typography.bodyMedium,
    color = MaterialTheme.colorScheme.error,
    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
)

/** Buttons at the end of a block, on a second line where they don't fit. */
@Composable
private fun Buttons(content: @Composable () -> Unit) = FlowRow(
    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
    verticalArrangement = Arrangement.spacedBy(4.dp),
    modifier = Modifier.fillMaxWidth(),
) { content() }

private fun Modifier.align28() = heightIn(max = 28.dp).aspectRatio(1f)

/** Keeps the page out of screenshots, recordings and a PC's view of this screen while it shows. */
@Composable
private fun KeepOffScreenshots() {
    val window = LocalActivity.current?.window
    DisposableEffect(window) {
        val before = window?.attributes?.flags ?: 0
        window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose {
            if (before and WindowManager.LayoutParams.FLAG_SECURE == 0) {
                window?.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
            }
        }
    }
}
