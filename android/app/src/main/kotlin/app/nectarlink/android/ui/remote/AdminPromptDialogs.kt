// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.graphics.BitmapFactory
import android.os.Build
import android.os.CancellationSignal
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.AdminCodeAsk
import app.nectarlink.android.core.AdminPrompt
import app.nectarlink.android.core.Core
import app.nectarlink.android.unlock.OwnerCheck
import app.nectarlink.android.usb.AdbState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** How long Allow control waits after a prompt comes up, so a tap meant for what was there before can't land on it. */
internal const val ALLOW_AFTER_MS = 1_000L

/** Over everything in the app: the administrator prompt a PC shows, or the code that lets this phone answer them. */
@Composable
internal fun AdminPromptHost(core: Core, pcName: (String) -> String) {
    val prompts = core.adminPrompts
    val prompt by prompts.prompt.collectAsStateWithLifecycle()
    prompt?.let { shown ->
        key(shown.pcId, shown.session) {
            val context = LocalContext.current
            val title = stringResource(R.string.pc_secure_desktop_prompt_title, pcName(shown.pcId))
            val allow = stringResource(R.string.pc_secure_desktop_allow)
            val question = remember { CancellationSignal() }
            // The prompt went while the finger was asked for: the question goes with it.
            DisposableEffect(Unit) { onDispose { question.cancel() } }
            var asking by remember { mutableStateOf(false) }
            Dialog(
                onDismissRequest = { prompts.stop(shown) },
                properties = DialogProperties(
                    dismissOnClickOutside = false,
                    usePlatformDefaultWidth = false,
                    decorFitsSystemWindows = false,
                    // Kept out of screenshots, recordings and what a PC sees of this phone.
                    securePolicy = SecureFlagPolicy.SecureOn,
                ),
            ) {
                AdminPromptView(
                    title = title,
                    picture = rememberPromptPicture(shown.picture),
                    live = shown.live,
                    armed = shown.armed,
                    asking = asking,
                    onAllow = {
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                            asking = true
                            OwnerCheck.ask(context, title, allow, question) { owner ->
                                asking = false
                                if (owner != null) prompts.allow(shown, owner)
                            }
                        }
                    },
                    onStop = { prompts.stop(shown) },
                    onTap = { x, y -> prompts.tap(shown, x, y) },
                )
            }
        }
    }

    val asks by prompts.codeAsks.collectAsStateWithLifecycle()
    val result by prompts.codeResult.collectAsStateWithLifecycle()
    val asked = asks.firstOrNull()
    if (asked != null) {
        val context = LocalContext.current
        val debugging by remember { AdbState.debuggingChanges(context) }
            .collectAsStateWithLifecycle(initialValue = AdbState.debugging(context))
        AdminCodeDialog(
            ask = asked,
            pcName = pcName(asked.pcId),
            debugging = debugging,
            onCode = { prompts.submitCode(asked.pcId, it) },
            onCancel = { prompts.cancelCode(asked.pcId) },
            onOpenDeveloper = { app.nectarlink.android.ui.settings.openDeveloperOptionsSettings(context) },
        )
    } else {
        result?.let { ended ->
            val text = when {
                ended.enrolled -> R.string.pc_secure_desktop_enroll_done
                ended.reason == "code_mismatch" -> R.string.pc_secure_desktop_enroll_mismatch
                else -> R.string.pc_secure_desktop_enroll_failed
            }
            AlertDialog(
                onDismissRequest = prompts::dismissResult,
                text = { Text(stringResource(text, pcName(ended.pcId))) },
                confirmButton = { TextButton(onClick = prompts::dismissResult) { Text(stringResource(R.string.action_done)) } },
            )
        }
    }
}

/** The newest picture, decoded off the main thread; the one before stays until it's ready. */
@Composable
private fun rememberPromptPicture(picture: AdminPrompt.Picture?): ImageBitmap? {
    var shown by remember { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(picture) {
        val jpeg = picture?.jpeg ?: return@LaunchedEffect
        withContext(Dispatchers.Default) {
            runCatching { BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size)?.asImageBitmap() }.getOrNull()
        }?.let { shown = it }
    }
    return shown
}

/**
 * The prompt as the PC shows it: two fingers zoom and move it, and once [armed] a tap clicks there.
 * Allow control works once a picture is there and live, a moment after it all came up.
 */
@Composable
internal fun AdminPromptView(
    title: String,
    picture: ImageBitmap?,
    live: Boolean,
    armed: Boolean,
    asking: Boolean,
    onAllow: () -> Unit,
    onStop: () -> Unit,
    onTap: (Float, Float) -> Unit,
) {
    var settled by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(ALLOW_AFTER_MS)
        settled = true
    }
    val words: @Composable () -> Unit = {
        Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
        Text(
            stringResource(
                when {
                    picture == null -> R.string.pc_secure_desktop_waiting
                    !live -> R.string.pc_secure_desktop_stale_hint
                    armed -> R.string.pc_secure_desktop_tap_hint
                    else -> R.string.pc_secure_desktop_unarmed_hint
                },
            ),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
    val buttons: @Composable () -> Unit = {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
            TextButton(onClick = onStop) { Text(stringResource(R.string.pc_secure_desktop_stop)) }
            if (!armed) {
                FilledTonalButton(onClick = onAllow, enabled = picture != null && live && settled && !asking) {
                    Text(stringResource(R.string.pc_secure_desktop_allow))
                }
            }
        }
    }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        BoxWithConstraints(Modifier.safeDrawingPadding().padding(16.dp)) {
            if (maxWidth > maxHeight) {
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    PromptPictureBox(picture, live, armed, title, onTap, Modifier.weight(1f).fillMaxHeight())
                    Column(Modifier.width(240.dp).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Column(
                            Modifier.weight(1f).verticalScroll(rememberScrollState()),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) { words() }
                        buttons()
                    }
                }
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    words()
                    PromptPictureBox(picture, live, armed, title, onTap, Modifier.weight(1f).fillMaxWidth())
                    buttons()
                }
            }
        }
    }
}

@Composable
private fun PromptPictureBox(
    picture: ImageBitmap?,
    live: Boolean,
    armed: Boolean,
    description: String,
    onTap: (Float, Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    if (picture == null) {
        Box(modifier, contentAlignment = Alignment.Center) { CircularProgressIndicator(Modifier.size(28.dp), strokeWidth = 2.5.dp) }
        return
    }
    val aspect = picture.width.toFloat() / picture.height
    var box by remember { mutableStateOf(Size.Zero) }
    var zoom by remember(box, aspect) { mutableStateOf(PromptPicture.start(box, aspect)) }
    val takesTaps by rememberUpdatedState(armed && live)
    val tapped by rememberUpdatedState(onTap)
    Canvas(
        modifier
            .testTag("admin-prompt-picture")
            .clipToBounds()
            .onSizeChanged { box = it.toSize() }
            .semantics { contentDescription = description }
            .pointerInput(box, aspect) {
                detectTapGestures { touch ->
                    if (takesTaps) PromptPicture.spot(zoom, box, aspect, touch)?.let { tapped(it.x, it.y) }
                }
            }
            .pointerInput(box, aspect) {
                detectTransformGestures { centroid, pan, spread, _ ->
                    zoom = PromptPicture.moved(zoom, box, aspect, centroid, pan, spread)
                }
            },
    ) {
        val place = PromptPicture.place(zoom, size, aspect)
        drawImage(
            image = picture,
            dstOffset = IntOffset(place.left.toInt(), place.top.toInt()),
            dstSize = IntSize(place.width.toInt(), place.height.toInt()),
            // Old: what's on the PC now may be something else.
            alpha = if (live) 1f else 0.4f,
        )
    }
}

/**
 * Asks for the code a PC shows, which lets this phone answer its administrator prompts. Nothing can
 * be typed while [debugging] is on: a computer that reaches this phone that way could read it.
 */
@Composable
internal fun AdminCodeDialog(
    ask: AdminCodeAsk,
    pcName: String,
    debugging: Boolean,
    onCode: (String) -> Unit,
    onCancel: () -> Unit,
    onOpenDeveloper: () -> Unit,
) {
    // Each new code from the PC opens an empty field.
    var code by remember(ask.pcId, ask.attempt) { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val open = !ask.checking && !debugging
    LaunchedEffect(ask.pcId, ask.attempt, open) { if (open) runCatching { focus.requestFocus() } }
    AlertDialog(
        // Only Cancel ends it: a stray tap beside it doesn't.
        onDismissRequest = {},
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text(stringResource(R.string.pc_secure_desktop_enroll_title, pcName)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    if (debugging) {
                        stringResource(R.string.pc_secure_desktop_enroll_debugging)
                    } else {
                        stringResource(
                            if (ask.retry) R.string.pc_secure_desktop_enroll_retry else R.string.pc_secure_desktop_enroll_ask_body,
                            pcName,
                        )
                    },
                    Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
                OutlinedTextField(
                    value = code,
                    onValueChange = { typed ->
                        val digits = typed.mapNotNull { it.digitToIntOrNull() }.joinToString("").take(CODE_DIGITS)
                        // The last digit sends it, once.
                        val complete = digits.length == CODE_DIGITS && code.length < CODE_DIGITS
                        code = digits
                        if (complete) onCode(digits)
                    },
                    enabled = open,
                    singleLine = true,
                    label = { Text(stringResource(R.string.pc_secure_desktop_enroll_field)) },
                    textStyle = MaterialTheme.typography.headlineSmall.copy(fontFamily = FontFamily.Monospace, letterSpacing = 4.sp),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                    trailingIcon = if (ask.checking) {
                        { CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) }
                    } else {
                        null
                    },
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
                Text(
                    stringResource(
                        if (ask.replacesPin) R.string.pc_secure_desktop_enroll_replaces else R.string.pc_secure_desktop_enroll_hint,
                        pcName,
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        confirmButton = {
            if (debugging) {
                TextButton(onClick = onOpenDeveloper) { Text(stringResource(R.string.elevated_open_developer)) }
            }
        },
        dismissButton = { TextButton(onClick = onCancel) { Text(stringResource(R.string.action_cancel)) } },
    )
}

private const val CODE_DIGITS = 6
