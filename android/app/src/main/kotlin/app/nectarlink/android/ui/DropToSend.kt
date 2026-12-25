// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Process
import android.view.DragAndDropPermissions
import android.view.DragEvent
import android.widget.Toast
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.draganddrop.dragAndDropTarget
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draganddrop.DragAndDropEvent
import androidx.compose.ui.draganddrop.DragAndDropTarget
import androidx.compose.ui.draganddrop.mimeTypes
import androidx.compose.ui.draganddrop.toAndroidDragEvent
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.clipboard.ShareDrops
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalReducedMotion
import java.util.WeakHashMap

/** Where a drag from another app is: none going, going elsewhere on screen, or over this place. */
private enum class DropPhase { Idle, Available, Over }

/**
 * Lets text, links, pictures and files dragged from another app (split
 * screen, a floating window) drop onto [content] and go to the PC (#1237).
 * A drop takes the share sheet's path ([SendActivity.dropIntent]): the same
 * PC choice, the same question before text or a link goes, the same checks
 * on the files. [pcId] sends to that device (its chat); null does what a
 * share does. [targetName] is who the highlight names, when it's known.
 * Off while [enabled] is false (Home's edit mode).
 */
@Composable
fun DropToSend(
    pcId: String?,
    targetName: String?,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val activity = LocalActivity.current
    var phase by remember { mutableStateOf(DropPhase.Idle) }
    val currentPcId by rememberUpdatedState(pcId)
    LaunchedEffect(enabled) {
        if (!enabled) phase = DropPhase.Idle
    }
    val target = remember(activity) {
        object : DragAndDropTarget {
            override fun onStarted(event: DragAndDropEvent) {
                phase = DropPhase.Available
            }

            override fun onEntered(event: DragAndDropEvent) {
                phase = DropPhase.Over
            }

            override fun onExited(event: DragAndDropEvent) {
                phase = DropPhase.Available
            }

            override fun onEnded(event: DragAndDropEvent) {
                phase = DropPhase.Idle
            }

            override fun onDrop(event: DragAndDropEvent): Boolean {
                phase = DropPhase.Idle
                val host = activity ?: return false
                return sendDrop(host, event.toAndroidDragEvent(), currentPcId)
            }
        }
    }
    val dropModifier = if (enabled && activity != null) {
        Modifier.dragAndDropTarget(
            shouldStartDragAndDrop = { ShareDrops.accepts(it.mimeTypes()) },
            target = target,
        )
    } else {
        Modifier
    }
    Box(modifier.then(dropModifier)) {
        content()
        DropHighlight(phase = if (enabled) phase else DropPhase.Idle, targetName = targetName)
    }
}

/**
 * The highlight over the drop place: a quiet outline while a drag is going
 * elsewhere, and the filled card naming where it goes while over it. Bloom's
 * primary container or Graphite's ink, never a success green.
 */
@Composable
private fun DropHighlight(phase: DropPhase, targetName: String?) {
    val reducedMotion = LocalReducedMotion.current
    val spec = tween<Float>(if (reducedMotion) 120 else 200)
    val shown by animateFloatAsState(if (phase == DropPhase.Idle) 0f else 1f, spec, label = "drop_shown")
    val over by animateFloatAsState(if (phase == DropPhase.Over) 1f else 0f, spec, label = "drop_over")
    if (shown == 0f) return
    val colors = MaterialTheme.colorScheme
    val shape = MaterialTheme.shapes.extraLarge
    Box(
        Modifier
            .fillMaxSize()
            .padding(12.dp)
            .graphicsLayer { alpha = shown }
            .background(colors.primaryContainer.copy(alpha = 0.92f * over), shape)
            .border(2.dp, if (phase == DropPhase.Over) colors.primary else colors.outline, shape),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
            modifier = Modifier
                .padding(24.dp)
                .graphicsLayer { alpha = over },
        ) {
            Icon(
                painterResource(NectarIcons.Send),
                contentDescription = null,
                tint = colors.onPrimaryContainer,
                modifier = Modifier.size(NectarIconSize.Xl),
            )
            Text(
                text = targetName?.let { stringResource(R.string.drop_send_to, it) } ?: stringResource(R.string.drop_send),
                style = MaterialTheme.typography.titleMedium,
                color = colors.onPrimaryContainer,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

/**
 * The previous drop's read grant per screen: kept until the next drop, so a
 * transfer still opening its files can read them, and released by Android
 * when the screen goes.
 */
private val heldDropPermissions = WeakHashMap<Activity, DragAndDropPermissions>()

/**
 * Hands what [event] dropped to [SendActivity] as a share. Content streams
 * need the drop's read grant, taken here; text and links need none. Says so
 * when nothing in the drop can be sent.
 */
private fun sendDrop(activity: Activity, event: DragEvent, pcId: String?): Boolean {
    val clip = event.clipData ?: return false
    val permissions: DragAndDropPermissions? = activity.requestDragAndDropPermissions(event)
    var hadStream = false
    val items = (0 until clip.itemCount).mapNotNull { index ->
        val item = clip.getItemAt(index) ?: return@mapNotNull null
        val uri = item.uri
        if (uri != null) hadStream = true
        val readable = permissions != null && uri != null && activity.checkUriPermission(
            uri,
            Process.myPid(),
            Process.myUid(),
            Intent.FLAG_GRANT_READ_URI_PERMISSION,
        ) == PackageManager.PERMISSION_GRANTED
        ShareDrops.item(
            uri = uri,
            scheme = uri?.scheme,
            uriText = uri?.toString(),
            readable = readable,
            text = item.text,
            html = item.htmlText,
        )
    }
    val plan = ShareDrops.plan(items)
    val started = plan != null && runCatching {
        activity.startActivity(SendActivity.dropIntent(activity, plan, pcId))
    }.isSuccess
    if (!started) {
        permissions?.release()
        val message = if (hadStream) R.string.transfer_nothing else R.string.clip_nothing_shared
        Toast.makeText(activity.applicationContext, message, Toast.LENGTH_SHORT).show()
        return false
    }
    heldDropPermissions.remove(activity)?.release()
    if (permissions != null && plan is ShareDrops.Plan.Files) {
        heldDropPermissions[activity] = permissions
    } else {
        permissions?.release()
    }
    return true
}
