// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.SecureDesktopInputEvent
import app.nectarlink.core.SecureDesktopKind
import app.nectarlink.core.TouchPhase
import java.security.MessageDigest

/**
 * Pure input mapping and fingerprint formatting for Windows secure-desktop
 * (`winsta0\Winlogon`) sessions. Kept pure so unit tests can verify every
 * filtering and coordinate rule without Android framework dependencies.
 */
object SecureDesktopInputMapper {
    private val ALLOWED_NAMED_KEYS = setOf(
        "enter",
        "backspace",
        "tab",
        "escape",
        "space",
        "left",
        "right",
        "up",
        "down",
        "home",
        "end",
        "page_up",
        "page_down",
        "delete",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "f11",
        "f12",
    )

    private val ALLOWED_MODS = setOf("ctrl", "alt", "shift")

    private val SHORTCUT_TO_CHORD = mapOf(
        "copy" to ("c" to listOf("ctrl")),
        "paste" to ("v" to listOf("ctrl")),
        "cut" to ("x" to listOf("ctrl")),
        "undo" to ("z" to listOf("ctrl")),
        "select_all" to ("a" to listOf("ctrl")),
    )

    /**
     * Maps a remote keyboard action to a [SecureDesktopInputEvent.Key], or
     * returns `null` if the key/modifier combination is disallowed on Winlogon
     * (for example `win`, `Win+*`, `lock`, `task_view`, or `Ctrl+Alt+Delete`).
     */
    fun mapRemoteKey(key: String, mods: List<String> = emptyList()): SecureDesktopInputEvent.Key? {
        if (mods.isEmpty()) {
            SHORTCUT_TO_CHORD[key]?.let { (mappedKey, mappedMods) ->
                return SecureDesktopInputEvent.Key(mappedKey, mappedMods)
            }
        }
        val cleanMods = mutableListOf<String>()
        for (m in mods) {
            if (m !in ALLOWED_MODS || m in cleanMods) return null
            cleanMods.add(m)
        }
        if (key == "delete" && "ctrl" in cleanMods && "alt" in cleanMods) {
            return null
        }
        if (key in ALLOWED_NAMED_KEYS) {
            return SecureDesktopInputEvent.Key(key, cleanMods)
        }
        if (key.length == 1 && cleanMods.isNotEmpty()) {
            val ch = key[0]
            if (ch in 'a'..'z' || ch in '0'..'9') {
                return SecureDesktopInputEvent.Key(key, cleanMods)
            }
        }
        return null
    }

    /**
     * Translates a [MirrorInputEvent] from `PcMirrorView` into one or more
     * encrypted [SecureDesktopInputEvent]s for the SYSTEM Winlogon helper.
     */
    fun mapMirrorInput(input: MirrorInputEvent): List<SecureDesktopInputEvent> = when (input) {
        is MirrorInputEvent.Touch -> {
            val x = input.x.coerceIn(0f, 1f)
            val y = input.y.coerceIn(0f, 1f)
            when (input.action) {
                TouchPhase.DOWN -> listOf(
                    SecureDesktopInputEvent.MoveAbs(x, y),
                    SecureDesktopInputEvent.Button("left", "down"),
                )
                TouchPhase.MOVE -> listOf(SecureDesktopInputEvent.MoveAbs(x, y))
                TouchPhase.UP -> listOf(
                    SecureDesktopInputEvent.MoveAbs(x, y),
                    SecureDesktopInputEvent.Button("left", "up"),
                )
            }
        }
        is MirrorInputEvent.Scroll -> listOf(
            SecureDesktopInputEvent.MoveAbs(input.x.coerceIn(0f, 1f), input.y.coerceIn(0f, 1f)),
            SecureDesktopInputEvent.Scroll(input.dx, input.dy),
        )
        is MirrorInputEvent.Text -> if (input.text.isNotEmpty()) {
            listOf(SecureDesktopInputEvent.Text(input.text))
        } else {
            emptyList()
        }
        is MirrorInputEvent.Key -> mapRemoteKey(input.key)?.let(::listOf).orEmpty()
    }

    /**
     * Short human-readable SHA-256 fingerprint of a 32-byte Windows SYSTEM
     * secure-desktop public key, shown when the key changes.
     */
    fun formatHostKeyFingerprint(hostKey: ByteArray): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(hostKey)
        return buildString(19) {
            for (i in 0 until 8) {
                if (i > 0 && i % 2 == 0) append(' ')
                val v = digest[i].toInt() and 0xFF
                append("0123456789ABCDEF"[v ushr 4])
                append("0123456789ABCDEF"[v and 0x0F])
            }
        }
    }
}

/**
 * Persistent calm indicator shown while a Windows secure-desktop (UAC prompt or
 * lock screen) session is active. Begins unarmed until the user explicitly taps
 * "Allow control". Never uses green for status.
 */
@Composable
fun SecureDesktopBanner(
    state: Core.SecureDesktopState,
    pcName: String,
    onAllow: () -> Unit,
    onStop: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val isLock = state.kind == SecureDesktopKind.LOCK
    val title = when {
        state.armed && isLock -> stringResource(R.string.pc_secure_desktop_controlling_lock)
        state.armed -> stringResource(R.string.pc_secure_desktop_controlling_prompt)
        isLock -> stringResource(R.string.pc_secure_desktop_lock_title, pcName)
        else -> stringResource(R.string.pc_secure_desktop_prompt_title, pcName)
    }
    val subtitle = stringResource(
        if (state.armed) R.string.pc_secure_desktop_armed_hint else R.string.pc_secure_desktop_unarmed_hint,
    )
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        border = BorderStroke(
            width = 1.dp,
            color = if (state.armed) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant,
        ),
        modifier = modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Lock),
                    contentDescription = null,
                    tint = if (state.armed) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    modifier = Modifier.size(NectarIconSize.Md),
                )
                Spacer(Modifier.width(10.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth(),
            ) {
                if (state.armed) {
                    OutlinedButton(onClick = onStop) {
                        Text(stringResource(R.string.pc_secure_desktop_stop))
                    }
                } else {
                    TextButton(onClick = onStop) {
                        Text(stringResource(R.string.pc_secure_desktop_stop))
                    }
                    FilledTonalButton(onClick = onAllow) {
                        Text(stringResource(R.string.pc_secure_desktop_allow))
                    }
                }
            }
        }
    }
}

/**
 * Confirmation dialog shown if a paired PC advertises a different Windows
 * SYSTEM secure-desktop key than the one previously pinned on this phone.
 */
@Composable
fun SecureDesktopKeyChangedDialog(
    pcName: String,
    hostKey: ByteArray,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val fingerprint = SecureDesktopInputMapper.formatHostKeyFingerprint(hostKey)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.pc_secure_desktop_key_changed_title)) },
        text = {
            Text(stringResource(R.string.pc_secure_desktop_key_changed_body, pcName, fingerprint))
        },
        confirmButton = {
            TextButton(onClick = onConfirm) {
                Text(stringResource(R.string.pc_secure_desktop_trust_key))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}
