// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.core.Device
import app.nectarlink.android.files.ANY_FILE
import app.nectarlink.android.files.pick
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.wifi.WifiSharing

/** What Home's cards can do with a PC. Made once, so a card never sees a new lambda. */
@Immutable
internal data class PcActions(
    val onRemote: (String) -> Unit,
    val onDeck: (String) -> Unit,
    val onDesk: (String) -> Unit,
    val onWebcam: (String) -> Unit,
    val onRecord: (String) -> Unit,
    val onSendFiles: (String, List<Uri>) -> Unit,
    val onSendFolder: (String, Uri) -> Unit,
    val onBrowseFiles: (String) -> Unit,
    val onChat: (String) -> Unit,
    val onRing: (String, Boolean) -> Unit,
    val onUnlock: (String) -> Unit,
    /** Locks the PC, or with `true` puts it to sleep. */
    val onPower: (String, Boolean) -> Unit,
    val onHibernate: (String) -> Unit,
    val onShutdown: (String) -> Unit,
    val onRestart: (String) -> Unit,
    val onScreenOff: (String) -> Unit,
)

/**
 * Whether an action works now. What a phone can prepare while the PC is away (sending, the
 * Desk clock, the chat) works offline too; the rest needs the PC.
 */
internal fun pcActionEnabled(device: Device, itemId: String): Boolean = when (itemId) {
    HomeCardItemIds.SEND_FILES, HomeCardItemIds.SEND_FOLDER -> !device.online || device.has("files.send")
    HomeCardItemIds.SEND_CLIPBOARD -> !device.online || device.usable("clipboard.auto_phone_to_pc")
    // A bedside clock works while the PC sleeps; it offers Wake then (#1219).
    HomeCardItemIds.DESK, HomeCardItemIds.CHAT -> true
    else -> device.online
}

/**
 * Hands [content] a tile for each action by its ID, whichever card it sits on, and holds what
 * the actions open: the file pickers and the question before turning the PC off.
 */
@Composable
internal fun PcTiles(
    device: Device,
    ringing: Boolean,
    actions: PcActions,
    content: @Composable (tile: (String) -> HomeTile?) -> Unit,
) {
    val context = LocalContext.current
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) actions.onSendFiles(device.id, uris)
    }
    val pickFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) actions.onSendFolder(device.id, tree)
    }
    var confirming by remember { mutableStateOf<String?>(null) }

    val labels = PC_ITEMS.associateWith { id ->
        stringResource(if (id == HomeCardItemIds.RING && ringing) R.string.action_stop_ringing else pcActionLabel(id))
    }

    fun act(id: String) {
        when (id) {
            HomeCardItemIds.REMOTE -> actions.onRemote(device.id)
            HomeCardItemIds.DECK -> actions.onDeck(device.id)
            HomeCardItemIds.DESK -> actions.onDesk(device.id)
            HomeCardItemIds.WEBCAM -> actions.onWebcam(device.id)
            HomeCardItemIds.RECORD -> actions.onRecord(device.id)
            HomeCardItemIds.SEND_FILES -> pickFiles.pick(context, ANY_FILE)
            HomeCardItemIds.SEND_FOLDER -> pickFolder.pick(context, null)
            HomeCardItemIds.SEND_CLIPBOARD -> SendActivity.sendClipboardNow(context, device.id)
            HomeCardItemIds.BROWSE_PC_FILES -> actions.onBrowseFiles(device.id)
            HomeCardItemIds.CHAT -> actions.onChat(device.id)
            HomeCardItemIds.SHARE_WIFI -> WifiSharing.requestOpen(device.id)
            HomeCardItemIds.RING -> actions.onRing(device.id, !ringing)
            HomeCardItemIds.UNLOCK -> actions.onUnlock(device.id)
            HomeCardItemIds.LOCK -> actions.onPower(device.id, false)
            HomeCardItemIds.SLEEP -> actions.onPower(device.id, true)
            HomeCardItemIds.HIBERNATE -> actions.onHibernate(device.id)
            HomeCardItemIds.SHUTDOWN, HomeCardItemIds.RESTART -> confirming = id
            HomeCardItemIds.SCREEN_OFF -> actions.onScreenOff(device.id)
        }
    }

    content { id ->
        labels[id]?.let { label ->
            HomeTile(
                id = id,
                label = label,
                icon = pcActionIcon(id, ringing),
                enabled = pcActionEnabled(device, id),
                look = pcActionLook(id),
                onClick = { act(id) },
            )
        }
    }

    confirming?.let { id ->
        val restart = id == HomeCardItemIds.RESTART
        AlertDialog(
            onDismissRequest = { confirming = null },
            containerColor = glassModalContainerColor(),
            title = {
                Text(stringResource(if (restart) R.string.restart_pc_title else R.string.shutdown_pc_title, device.name))
            },
            text = { Text(stringResource(if (restart) R.string.restart_pc_text else R.string.shutdown_pc_text)) },
            confirmButton = {
                TextButton(onClick = {
                    confirming = null
                    if (restart) actions.onRestart(device.id) else actions.onShutdown(device.id)
                }) { Text(labels[id].orEmpty()) }
            },
            dismissButton = {
                TextButton(onClick = { confirming = null }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

/** Every action a card about a PC can hold. The radios are switches, not one of these. */
private val PC_ITEMS: List<String> = listOf(
    HomeCardItemIds.REMOTE,
    HomeCardItemIds.DECK,
    HomeCardItemIds.DESK,
    HomeCardItemIds.WEBCAM,
    HomeCardItemIds.RECORD,
    HomeCardItemIds.SEND_FILES,
    HomeCardItemIds.SEND_FOLDER,
    HomeCardItemIds.SEND_CLIPBOARD,
    HomeCardItemIds.BROWSE_PC_FILES,
    HomeCardItemIds.CHAT,
    HomeCardItemIds.SHARE_WIFI,
    HomeCardItemIds.RING,
    HomeCardItemIds.UNLOCK,
    HomeCardItemIds.LOCK,
    HomeCardItemIds.SLEEP,
    HomeCardItemIds.HIBERNATE,
    HomeCardItemIds.SHUTDOWN,
    HomeCardItemIds.RESTART,
    HomeCardItemIds.SCREEN_OFF,
)

/** Control PC leads its card; what locks the PC or turns it off stays quiet. */
private fun pcActionLook(id: String): TileLook = when (id) {
    HomeCardItemIds.REMOTE -> TileLook.PRIMARY
    HomeCardItemIds.UNLOCK,
    HomeCardItemIds.LOCK,
    HomeCardItemIds.SLEEP,
    HomeCardItemIds.HIBERNATE,
    HomeCardItemIds.SHUTDOWN,
    HomeCardItemIds.RESTART,
    HomeCardItemIds.SCREEN_OFF,
    -> TileLook.OUTLINED
    else -> TileLook.TONAL
}

private fun pcActionIcon(id: String, ringing: Boolean): Int = when (id) {
    HomeCardItemIds.REMOTE, HomeCardItemIds.SCREEN_OFF -> NectarIcons.Desktop
    HomeCardItemIds.DECK -> NectarIcons.Dashboard
    HomeCardItemIds.DESK -> NectarIcons.Schedule
    HomeCardItemIds.WEBCAM -> NectarIcons.Videocam
    HomeCardItemIds.RECORD -> NectarIcons.Mic
    HomeCardItemIds.SEND_FILES -> NectarIcons.Send
    HomeCardItemIds.SEND_FOLDER -> NectarIcons.Folder
    HomeCardItemIds.SEND_CLIPBOARD -> NectarIcons.Clipboard
    HomeCardItemIds.BROWSE_PC_FILES -> NectarIcons.FolderOpen
    HomeCardItemIds.CHAT -> NectarIcons.Chat
    HomeCardItemIds.SHARE_WIFI -> NectarIcons.Wifi
    HomeCardItemIds.RING -> NectarIcons.forRing(ringing)
    HomeCardItemIds.UNLOCK -> NectarIcons.LockOpen
    HomeCardItemIds.LOCK -> NectarIcons.Lock
    HomeCardItemIds.SLEEP, HomeCardItemIds.HIBERNATE -> NectarIcons.DarkMode
    HomeCardItemIds.RESTART -> NectarIcons.Restart
    else -> NectarIcons.Power
}
