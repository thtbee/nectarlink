// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import android.graphics.BitmapFactory
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.SecureDesktopInputEvent
import app.nectarlink.core.TouchPhase
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Turns Screen view touches into consent-prompt input: a tap is one `Tap`
 * record (the move and the click together), and only a finger that moves
 * becomes a drag with its own down, moves and up.
 */
class SecureDesktopTouchMapper {
    private var downAt: Pair<Float, Float>? = null
    private var dragging = false

    fun reset() {
        downAt = null
        dragging = false
    }

    fun map(phase: TouchPhase, x: Float, y: Float): List<SecureDesktopInputEvent> {
        val cx = x.coerceIn(0f, 1f)
        val cy = y.coerceIn(0f, 1f)
        return when (phase) {
            TouchPhase.DOWN -> {
                downAt = cx to cy
                dragging = false
                emptyList()
            }
            TouchPhase.MOVE -> {
                val start = downAt ?: return emptyList()
                if (!dragging) {
                    val moved = kotlin.math.abs(cx - start.first) > DRAG_SLOP || kotlin.math.abs(cy - start.second) > DRAG_SLOP
                    if (!moved) return emptyList()
                    dragging = true
                    listOf(
                        SecureDesktopInputEvent.MoveAbs(start.first, start.second),
                        SecureDesktopInputEvent.Button("left", "down"),
                        SecureDesktopInputEvent.MoveAbs(cx, cy),
                    )
                } else {
                    listOf(SecureDesktopInputEvent.MoveAbs(cx, cy))
                }
            }
            TouchPhase.UP -> {
                val start = downAt
                val wasDragging = dragging
                reset()
                when {
                    start == null -> emptyList()
                    wasDragging -> listOf(
                        SecureDesktopInputEvent.MoveAbs(cx, cy),
                        SecureDesktopInputEvent.Button("left", "up"),
                    )
                    // One record: no one can deliver the click without the move.
                    else -> listOf(SecureDesktopInputEvent.Tap(start.first, start.second, "left"))
                }
            }
        }
    }

    private companion object {
        /** How far, as a share of the screen, a finger moves before a tap becomes a drag. */
        const val DRAG_SLOP = 0.01f
    }
}

/**
 * What a consent prompt accepts from the phone: the pointer and the keys a
 * Yes or No needs. No typed text, no modifiers, no shortcuts.
 */
object SecureDesktopInputMapper {
    /** Mirrors the core's list (`secure_desktop::KEYS`). */
    val KEYS = setOf("tab", "enter", "escape", "space", "left", "right", "up", "down")

    /** One of [KEYS] with no modifiers, or `null` for anything else. */
    fun mapRemoteKey(key: String, mods: List<String> = emptyList()): SecureDesktopInputEvent.Key? =
        if (mods.isEmpty() && key in KEYS) SecureDesktopInputEvent.Key(key) else null

    /** Screen view input as consent-prompt input; text is dropped. */
    fun mapMirrorInput(input: MirrorInputEvent, touch: SecureDesktopTouchMapper): List<SecureDesktopInputEvent> =
        when (input) {
            is MirrorInputEvent.Touch -> touch.map(input.action, input.x, input.y)
            is MirrorInputEvent.Scroll -> listOf(
                SecureDesktopInputEvent.ScrollAt(input.x.coerceIn(0f, 1f), input.y.coerceIn(0f, 1f), input.dx, input.dy),
            )
            is MirrorInputEvent.Text -> emptyList()
            is MirrorInputEvent.Key -> mapRemoteKey(input.key)?.let(::listOf).orEmpty()
            // A controller has nothing to press on a consent prompt.
            is MirrorInputEvent.Gamepad -> emptyList()
        }
}

/** The newest authenticated picture of the prompt, decoded off the main thread. */
@Composable
fun rememberSecureDesktopPicture(state: Core.SecureDesktopState?): ImageBitmap? {
    var bitmap by remember(state?.sessionKey) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(state?.sessionKey, state?.frameSeq) {
        val jpeg = state?.frameJpeg ?: return@LaunchedEffect
        val decoded = withContext(Dispatchers.Default) {
            runCatching { BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size)?.asImageBitmap() }.getOrNull()
        }
        if (decoded != null) bitmap = decoded
    }
    return bitmap
}

/**
 * The bar shown while a consent prompt is up on the PC. Allow control works
 * only once an authenticated picture has arrived and while it's live; with
 * [showPicture] (any mode but Screen) the bar shows that picture itself.
 * Never green.
 */
@Composable
fun SecureDesktopBanner(
    state: Core.SecureDesktopState,
    pcName: String,
    picture: ImageBitmap?,
    showPicture: Boolean,
    onAllow: () -> Unit,
    onStop: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val title = if (state.armed) {
        stringResource(R.string.pc_secure_desktop_controlling_prompt)
    } else {
        stringResource(R.string.pc_secure_desktop_prompt_title, pcName)
    }
    val subtitle = stringResource(
        when {
            !state.live -> R.string.pc_secure_desktop_stale_hint
            picture == null -> R.string.pc_secure_desktop_waiting
            state.armed -> R.string.pc_secure_desktop_armed_hint
            else -> R.string.pc_secure_desktop_unarmed_hint
        },
    )
    // A second after the bar first shows, so a tap meant for something else
    // can't land on Allow when a prompt pops up under the finger.
    var settled by remember(state.sessionKey) { mutableStateOf(false) }
    LaunchedEffect(state.sessionKey) {
        kotlinx.coroutines.delay(ALLOW_DELAY_MS)
        settled = true
    }
    val canAllow = picture != null && state.live && settled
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
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Icon(
                    painter = painterResource(NectarIcons.Lock),
                    contentDescription = null,
                    tint = if (state.armed) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(NectarIconSize.Md),
                )
                Spacer(Modifier.width(10.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(text = title, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurface)
                    Text(text = subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (showPicture) {
                val aspect = if (state.width > 0 && state.height > 0) state.width.toFloat() / state.height else 16f / 9f
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = 220.dp)
                        .aspectRatio(aspect, matchHeightConstraintsFirst = true)
                        .clip(RoundedCornerShape(8.dp)),
                ) {
                    if (picture != null) {
                        Image(
                            bitmap = picture,
                            contentDescription = stringResource(R.string.pc_secure_desktop_prompt_title, pcName),
                            contentScale = ContentScale.Fit,
                            modifier = Modifier
                                .fillMaxWidth()
                                .alpha(if (state.live) 1f else 0.4f),
                        )
                    } else {
                        CircularProgressIndicator(modifier = Modifier.size(24.dp), strokeWidth = 2.dp)
                    }
                }
            }
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth(),
            ) {
                if (state.armed) {
                    OutlinedButton(onClick = onStop) { Text(stringResource(R.string.pc_secure_desktop_stop)) }
                } else {
                    TextButton(onClick = onStop) { Text(stringResource(R.string.pc_secure_desktop_stop)) }
                    FilledTonalButton(onClick = onAllow, enabled = canAllow) {
                        Text(stringResource(R.string.pc_secure_desktop_allow))
                    }
                }
            }
        }
    }
}

/** How long Allow control waits after the bar first shows. */
private const val ALLOW_DELAY_MS = 1_000L

/**
 * App-wide: when a PC's setup step asks to enroll this phone for its admin
 * prompts, asks for the code that PC shows on its screen, then says how it
 * ended. Opens by itself; Cancel ends it. After a code that didn't match the
 * same dialog stays, and the PC shows a new code.
 */
@Composable
fun SecureDesktopEnrollHost(core: Core, pcName: (String) -> String) {
    val asks by core.secureDesktopEnroll.collectAsStateWithLifecycle()
    val result by core.secureDesktopEnrollResult.collectAsStateWithLifecycle()
    val asked = asks.firstOrNull()
    if (asked != null) {
        val name = pcName(asked.pcId)
        // Keyed on each start: a new code from the PC opens an empty field.
        var code by remember(asked.pcId, asked.attempt) { mutableStateOf("") }
        val focus = remember { androidx.compose.ui.focus.FocusRequester() }
        LaunchedEffect(asked.pcId, asked.attempt, asked.checking) {
            if (!asked.checking) runCatching { focus.requestFocus() }
        }
        AlertDialog(
            // Only Cancel ends it: a stray tap outside mustn't drop the step.
            onDismissRequest = {},
            title = { Text(stringResource(R.string.pc_secure_desktop_enroll_title, name)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(
                        stringResource(
                            if (asked.retry) R.string.pc_secure_desktop_enroll_retry else R.string.pc_secure_desktop_enroll_ask_body,
                            name,
                        ),
                    )
                    androidx.compose.material3.OutlinedTextField(
                        value = code,
                        onValueChange = { typed ->
                            val digits = typed.filter(Char::isDigit).take(6)
                            code = digits
                            // Six digits is the whole code: send it, no extra tap.
                            if (digits.length == 6 && !asked.checking) core.submitSecureDesktopCode(asked.pcId, digits)
                        },
                        enabled = !asked.checking,
                        singleLine = true,
                        label = { Text(stringResource(R.string.pc_secure_desktop_enroll_field)) },
                        textStyle = MaterialTheme.typography.headlineSmall.copy(
                            fontFamily = FontFamily.Monospace,
                            letterSpacing = 4.sp,
                        ),
                        keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(
                            keyboardType = androidx.compose.ui.text.input.KeyboardType.NumberPassword,
                        ),
                        trailingIcon = if (asked.checking) {
                            { CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp) }
                        } else {
                            null
                        },
                        modifier = Modifier
                            .fillMaxWidth()
                            .focusRequester(focus),
                    )
                    Text(
                        stringResource(
                            if (asked.replacesPin) R.string.pc_secure_desktop_enroll_replaces else R.string.pc_secure_desktop_enroll_hint,
                            name,
                        ),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = { core.cancelSecureDesktopEnroll(asked.pcId) }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
    if (asked == null) {
        result?.let { ended ->
            val name = pcName(ended.pcId)
            val text = when {
                ended.enrolled -> stringResource(R.string.pc_secure_desktop_enroll_done, name)
                ended.reason == "code_mismatch" -> stringResource(R.string.pc_secure_desktop_enroll_mismatch, name)
                else -> stringResource(R.string.pc_secure_desktop_enroll_failed, name)
            }
            AlertDialog(
                onDismissRequest = { core.dismissSecureDesktopEnrollResult() },
                text = { Text(text) },
                confirmButton = {
                    TextButton(onClick = { core.dismissSecureDesktopEnrollResult() }) {
                        Text(stringResource(R.string.action_done))
                    }
                },
            )
        }
    }
}
