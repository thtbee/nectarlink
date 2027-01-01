// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.pairing

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.LocalNetwork
import app.nectarlink.android.core.NetworkBlock
import app.nectarlink.android.ui.rememberPermissionRequest
import app.nectarlink.core.PairingFailure
import app.nectarlink.core.PairingUnreached
import kotlinx.coroutines.delay

/** A button under a failed pairing. */
internal class PairingStep(val label: String, val run: () -> Unit)

/** What went wrong with a pairing, and what the user can do about it, the likeliest first. */
internal class PairingTrouble(val text: String, val detail: String?, val steps: List<PairingStep>)

/** What to say about a PC that couldn't be reached. */
@StringRes
internal fun unreachedText(why: PairingUnreached?): Int = when (why) {
    PairingUnreached.NO_NETWORK -> R.string.pair_unreached_no_network
    PairingUnreached.OTHER_NETWORK -> R.string.pair_unreached_other_network
    PairingUnreached.SHUT_OUT -> R.string.pair_unreached_shut_out
    PairingUnreached.NO_ANSWER -> R.string.pair_unreached_no_answer
    null -> R.string.pair_failed_unreachable
}

/** What to say when Android keeps the network from this app, so that no PC can answer. */
@StringRes
internal fun blockedText(block: NetworkBlock): Int = when (block) {
    NetworkBlock.PERMISSION -> R.string.network_permission_off
    NetworkBlock.VPN -> R.string.pair_blocked_vpn
}

/** Whether joining another network is what helps. */
internal fun wifiHelps(why: PairingUnreached?): Boolean =
    why == PairingUnreached.NO_NETWORK || why == PairingUnreached.OTHER_NETWORK

@Composable
internal fun pairingTrouble(failure: PairingFailure, actions: PairingActions): PairingTrouble {
    val again = stringResource(R.string.action_try_again)
    if (failure != PairingFailure.Unreachable) {
        return PairingTrouble(failureText(failure), null, listOf(PairingStep(again, actions::reset)))
    }
    val context = LocalContext.current
    // Without Android 17's local network permission no PC can be reached, and
    // every try fails as unreachable: say why and offer the permission
    // instead of blaming the network (#1204).
    var localNetwork by remember { mutableStateOf(LocalNetwork.granted(context)) }
    val ask = rememberPermissionRequest { localNetwork = LocalNetwork.granted(context) }
    val tryAgain = PairingStep(again, actions::tryAgain)
    val scan = PairingStep(stringResource(R.string.action_scan_instead), actions::reset)
    if (!localNetwork) {
        val allow = PairingStep(stringResource(R.string.action_allow)) { ask.ask(LocalNetwork.PERMISSION) }
        return PairingTrouble(stringResource(R.string.local_network_text), null, listOf(allow, tryAgain))
    }
    // The PC never heard from this phone then: nothing on the PC is to blame.
    val block = remember { NetworkBlock.now(context) }
    if (block != null) {
        val open = when (block) {
            NetworkBlock.PERMISSION -> PairingStep(stringResource(R.string.action_app_info)) { openAppInfo(context) }
            NetworkBlock.VPN -> PairingStep(stringResource(R.string.pair_open_vpn)) { openVpnSettings(context) }
        }
        return PairingTrouble(stringResource(blockedText(block)), null, listOf(open, tryAgain, scan))
    }
    val why = remember { actions.unreached() }
    val vpn = remember { LocalNetwork.vpnOn(context) }
    val steps = buildList {
        add(tryAgain)
        if (wifiHelps(why)) add(PairingStep(stringResource(R.string.pair_open_wifi)) { openWifiSettings(context) })
        add(scan)
    }
    return PairingTrouble(
        stringResource(unreachedText(why)),
        if (vpn) stringResource(R.string.pair_unreached_vpn) else null,
        steps,
    )
}

private fun openWifiSettings(context: Context) =
    openSettings(context, Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))

private fun openVpnSettings(context: Context) =
    openSettings(context, Intent(Settings.ACTION_VPN_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))

/** The app's page in Android's settings, where its permissions are. */
internal fun openAppInfo(context: Context) = openSettings(context, BackgroundAccess.appDetailsIntent(context))

private fun openSettings(context: Context, page: Intent) {
    try {
        context.startActivity(page)
    } catch (_: ActivityNotFoundException) {
        // A device without that page: the text says what to do.
    }
}

/** How long a PC may take to answer before the wait says what to check. */
private const val SLOW_AFTER_MS = 7_000L

/** Says what to check once reaching the PC takes long. */
@Composable
internal fun StillTrying(modifier: Modifier = Modifier) {
    var slow by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(SLOW_AFTER_MS)
        slow = true
    }
    if (slow) {
        Text(
            stringResource(R.string.pair_still_trying),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = modifier
                .fillMaxWidth()
                .padding(top = 16.dp)
                .semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
}
