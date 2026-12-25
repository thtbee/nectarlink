// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.RingtoneManager
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.core.content.IntentCompat
import androidx.core.net.toUri
import app.nectarlink.android.R
import app.nectarlink.android.core.RingSound
import app.nectarlink.android.core.Ringer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Settings › Sound and media › Ring sound: the sound that rings this phone when a PC
 * finds it, picked with Android's ringtone picker, which previews each sound as it's
 * tapped. "Default" keeps the alarm sound it always rang with.
 */
@Composable
internal fun SettingsCardScope.RingSoundRow() {
    val context = LocalContext.current
    var picked by remember { mutableStateOf(Ringer.ringSound(context)) }
    val name by produceState<String?>(initialValue = null, picked) {
        value = picked?.let { uri -> withContext(Dispatchers.IO) { soundTitle(context, uri) } }
    }
    val pickerTitle = stringResource(R.string.settings_ring_sound_picker)
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        if (result.resultCode != Activity.RESULT_OK) return@rememberLauncherForActivityResult
        val uri = result.data?.let {
            IntentCompat.getParcelableExtra(it, RingtoneManager.EXTRA_RINGTONE_PICKED_URI, Uri::class.java)
        }
        val chosen = RingSound.fromPicker(uri?.toString(), DEFAULT_SOUNDS)
        Ringer.setRingSound(context, chosen)
        picked = chosen
    }
    NavRow(
        key = SettingRow.RING_SOUND.key,
        title = stringResource(R.string.settings_ring_sound),
        hint = if (picked == null) {
            stringResource(R.string.settings_ring_sound_default)
        } else {
            stringResource(R.string.settings_ring_sound_custom, name ?: stringResource(R.string.settings_ring_sound_unnamed))
        },
        onClick = { runCatching { launcher.launch(pickerIntent(picked, pickerTitle)) } },
    )
}

/** Android's addresses that follow the system's default sounds. */
private val DEFAULT_SOUNDS = setOf(
    Settings.System.DEFAULT_ALARM_ALERT_URI.toString(),
    Settings.System.DEFAULT_RINGTONE_URI.toString(),
    Settings.System.DEFAULT_NOTIFICATION_URI.toString(),
)

private fun pickerIntent(picked: String?, title: String): Intent =
    Intent(RingtoneManager.ACTION_RINGTONE_PICKER)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_TYPE, RingtoneManager.TYPE_ALARM or RingtoneManager.TYPE_RINGTONE)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_TITLE, title)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_SHOW_DEFAULT, true)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_SHOW_SILENT, false)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_DEFAULT_URI, Settings.System.DEFAULT_ALARM_ALERT_URI)
        .putExtra(
            RingtoneManager.EXTRA_RINGTONE_EXISTING_URI,
            picked?.toUri() ?: Settings.System.DEFAULT_ALARM_ALERT_URI,
        )

/** The sound's name as Android shows it, or null when it can't tell. */
private fun soundTitle(context: Context, uri: String): String? =
    runCatching { RingtoneManager.getRingtone(context, uri.toUri())?.getTitle(context) }
        .getOrNull()
        ?.takeIf { it.isNotBlank() }
