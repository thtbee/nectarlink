// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.graphics.BitmapFactory
import android.os.Build
import android.os.CancellationSignal
import androidx.compose.foundation.Canvas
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
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.runtime.rememberCoroutineScope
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
import androidx.compose.ui.res.painterResource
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
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.pairing.KeepUncovered
import app.nectarlink.android.ui.pairing.rememberAnswerReady
import app.nectarlink.android.unlock.FingerCheck
import app.nectarlink.android.usb.AdbState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Over everything in the app: the administrator prompt a PC shows, or the code that lets this phone answer them. */
@Composable
internal fun AdminPromptHost(core: Core, pcName: (String) -> String) {
    val prompts = core.adminPrompts
    val prompt by prompts.prompt.collectAsStateWithLifecycle()
    prompt?.let { shown ->
        key(shown.pcId, shown.session) {
            val context = LocalContext.current
            val name = pcName(shown.pcId)
            val title = stringResource(R.string.pc_secure_desktop_prompt_title, name)
            val question = stringResource(R.string.pc_secure_desktop_finger_title, name)
            val means = stringResource(R.string.pc_secure_desktop_finger_text)
            val scope = rememberCoroutineScope()
            val cancel = remember { CancellationSignal() }
            // The prompt went while the finger was asked for: the question goes with it.
            DisposableEffect(Unit) { onDispose { cancel.cancel() } }
            var asking by remember { mutableStateOf(false) }
            var keyGone by remember { mutableStateOf(false) }
            val sayYes = {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !asking && prompts.takesAnswer(shown)) {
                    asking = true
                    scope.launch {
                        val signer = withContext(Dispatchers.IO) { core.promptKeys.signer(shown.pcId) }
                        if (signer == null) {
                            asking = false
                            keyGone = true
                            return@launch
                        }
                        FingerCheck.ask(context, question, means, signer, cancel) { allowed ->
                            scope.launch {
                                // Good for this one signature: the next Yes needs the finger again.
                                val signature = withContext(Dispatchers.IO) {
                                    runCatching {
                                        allowed?.run {
                                            update(shown.yesToSign.toByteArray())
                                            sign()
                                        }
                                    }.getOrNull()
                                }
                                asking = false
                                if (signature != null) prompts.yes(shown, signature)
                            }
                        }
                    }
                }
            }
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
                KeepUncovered()
                AdminPromptView(
                    title = title,
                    picture = rememberPromptPicture(shown.picture),
                    live = shown.live,
                    answered = shown.answered,
                    asking = asking,
                    says = if (keyGone) stringResource(R.string.pc_secure_desktop_key_gone, name) else null,
                    // Android's own question says it, unless only the sensor waits.
                    finger = if (asking && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && FingerCheck.sensorOnly(context)) {
                        stringResource(R.string.pc_secure_desktop_finger_touch, name)
                    } else {
                        null
                    },
                    onYes = { sayYes() },
                    onNo = { prompts.no(shown) },
                    onStop = { prompts.stop(shown) },
                )
            }
        }
    }

    val asks by prompts.codeAsks.collectAsStateWithLifecycle()
    val result by prompts.codeResult.collectAsStateWithLifecycle()
    val asked = asks.firstOrNull()
    if (asked != null && !asked.opened) {
        AdminCodeOffer(
            pcName = pcName(asked.pcId),
            onOpen = { prompts.openCode(asked.pcId) },
            onCancel = { prompts.cancelCode(asked.pcId) },
        )
    } else if (asked != null) {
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
 * The prompt as the PC shows it, to look at: two fingers zoom and move it. Yes and No are the
 * phone's own buttons, so it's always clear which of the two a finger is asked for. Both wait for a
 * live picture, and a moment after it all came up. [says] goes before the usual hint. [finger] asks
 * for the finger beside the buttons, where Yes was just pressed: nothing else on the phone does.
 */
@Composable
internal fun AdminPromptView(
    title: String,
    picture: ImageBitmap?,
    live: Boolean,
    answered: Boolean,
    asking: Boolean,
    says: String?,
    onYes: () -> Unit,
    onNo: () -> Unit,
    onStop: () -> Unit,
    finger: String? = null,
) {
    val settled = rememberAnswerReady(Unit)
    val words: @Composable () -> Unit = {
        Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
        Text(
            when {
                picture == null -> stringResource(R.string.pc_secure_desktop_waiting)
                answered -> stringResource(R.string.pc_secure_desktop_answered)
                !live -> stringResource(R.string.pc_secure_desktop_stale_hint)
                else -> says ?: stringResource(R.string.pc_secure_desktop_check_hint)
            },
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
    val buttons: @Composable () -> Unit = {
        val open = picture != null && live && settled && !answered
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (finger != null && open) FingerAsk(finger)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                // No goes on working while the finger is asked for.
                OutlinedButton(onClick = onNo, modifier = Modifier.weight(1f), enabled = open) {
                    Text(stringResource(R.string.pc_secure_desktop_no))
                }
                FilledTonalButton(onClick = onYes, modifier = Modifier.weight(1f), enabled = open && !asking) {
                    Text(stringResource(R.string.pc_secure_desktop_yes))
                }
            }
            TextButton(onClick = onStop, modifier = Modifier.align(Alignment.End)) {
                Text(stringResource(R.string.pc_secure_desktop_stop))
            }
        }
    }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        BoxWithConstraints(Modifier.safeDrawingPadding().padding(16.dp)) {
            if (maxWidth > maxHeight) {
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    PromptPictureBox(picture, live, title, Modifier.weight(1f).fillMaxHeight())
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
                    PromptPictureBox(picture, live, title, Modifier.weight(1f).fillMaxWidth())
                    buttons()
                }
            }
        }
    }
}

@Composable
private fun FingerAsk(text: String) {
    Surface(
        Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.primaryContainer,
    ) {
        Row(
            Modifier.padding(12.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Assertive },
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(NectarIcons.Pref.Fingerprint), contentDescription = null, modifier = Modifier.size(32.dp))
            Text(text, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable
private fun PromptPictureBox(
    picture: ImageBitmap?,
    live: Boolean,
    description: String,
    modifier: Modifier = Modifier,
) {
    if (picture == null) {
        Box(modifier, contentAlignment = Alignment.Center) { CircularProgressIndicator(Modifier.size(28.dp), strokeWidth = 2.5.dp) }
        return
    }
    val aspect = picture.width.toFloat() / picture.height
    var box by remember { mutableStateOf(Size.Zero) }
    var zoom by remember(box, aspect) { mutableStateOf(PromptPicture.start(box, aspect)) }
    Canvas(
        modifier
            .testTag("admin-prompt-picture")
            .clipToBounds()
            .onSizeChanged { box = it.toSize() }
            .semantics { contentDescription = description }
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

/** A PC shows a code for this phone. Any paired PC can say so, so its owner opens the box for it first. */
@Composable
internal fun AdminCodeOffer(pcName: String, onOpen: () -> Unit, onCancel: () -> Unit) {
    val ready = rememberAnswerReady(pcName)
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(stringResource(R.string.pc_secure_desktop_enroll_title, pcName)) },
        text = {
            KeepUncovered()
            Text(stringResource(R.string.pc_secure_desktop_enroll_offer, pcName))
        },
        confirmButton = {
            TextButton(onClick = onOpen, enabled = ready) { Text(stringResource(R.string.pc_secure_desktop_enroll_open)) }
        },
        dismissButton = { TextButton(onClick = onCancel) { Text(stringResource(R.string.action_not_now)) } },
    )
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
            KeepUncovered()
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
