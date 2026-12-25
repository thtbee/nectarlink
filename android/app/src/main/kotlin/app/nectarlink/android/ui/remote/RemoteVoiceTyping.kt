// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.buttonShape
import app.nectarlink.android.ui.rememberPermissionRequest
import app.nectarlink.android.R
import app.nectarlink.android.core.Core

private enum class DictateError {
    NoRecognizer,
    PermissionNeeded,
    NoSpeech,
    Failed,
}

private sealed interface DictateState {
    data class Idle(val lastTyped: String? = null) : DictateState
    data class Listening(val partial: String = "") : DictateState
    data class Typing(val text: String) : DictateState
    data class Error(val kind: DictateError) : DictateState
}

@Composable
internal fun VoiceTypingBar(
    pcId: String,
    pcName: String,
    core: Core,
    utteranceJoiner: UtteranceJoiner,
    onStatus: (Core.RemoteAccess) -> Unit,
    onActiveChange: (Boolean) -> Unit = {},
) {
    val context = LocalContext.current
    var state by remember(pcId) { mutableStateOf<DictateState>(DictateState.Idle()) }
    var recognizer by remember { mutableStateOf<SpeechRecognizer?>(null) }
    var preferOnDevice by remember { mutableStateOf(true) }
    val active = state is DictateState.Listening || state is DictateState.Typing
    LaunchedEffect(active) { onActiveChange(active) }
    DisposableEffect(Unit) { onDispose { onActiveChange(false) } }

    fun destroyRecognizer() {
        runCatching {
            recognizer?.cancel()
            recognizer?.destroy()
        }
        recognizer = null
    }

    DisposableEffect(pcId) {
        onDispose {
            destroyRecognizer()
        }
    }

    fun startRecognition(allowOnDevice: Boolean = preferOnDevice) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            state = DictateState.Error(DictateError.PermissionNeeded)
            return
        }

        destroyRecognizer()

        val useOnDevice = allowOnDevice &&
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            runCatching { SpeechRecognizer.isOnDeviceRecognitionAvailable(context) }.getOrDefault(false)

        val defaultAvailable = runCatching { SpeechRecognizer.isRecognitionAvailable(context) }.getOrDefault(false)
        if (!useOnDevice && !defaultAvailable) {
            state = DictateState.Error(DictateError.NoRecognizer)
            return
        }

        val sr = runCatching {
            if (useOnDevice && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
            } else {
                SpeechRecognizer.createSpeechRecognizer(context)
            }
        }.getOrNull()

        if (sr == null) {
            state = DictateState.Error(DictateError.NoRecognizer)
            return
        }

        var readyForSpeech = false
        var latestPartial = ""

        sr.setRecognitionListener(object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) {
                readyForSpeech = true
                state = DictateState.Listening(partial = latestPartial)
            }

            override fun onBeginningOfSpeech() {}
            override fun onRmsChanged(rmsdB: Float) {}
            override fun onBufferReceived(buffer: ByteArray?) {}
            override fun onEndOfSpeech() {}

            override fun onPartialResults(partialResults: Bundle?) {
                val partial = partialResults
                    ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull()
                    ?.let { UtteranceJoiner.sanitizeUtterance(it) }
                    .orEmpty()
                if (partial.isNotEmpty()) {
                    latestPartial = partial
                    state = DictateState.Listening(partial = partial)
                }
            }

            override fun onResults(results: Bundle?) {
                val raw = results
                    ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull()
                    ?.takeIf { it.isNotBlank() }
                    ?: latestPartial
                val joined = utteranceJoiner.next(raw)
                if (joined.isEmpty()) {
                    state = DictateState.Error(DictateError.NoSpeech)
                    return
                }
                val preview = joined.trimStart()
                state = DictateState.Typing(preview)
                core.remoteText(pcId, joined, evenLate = true) { access ->
                    onStatus(access)
                    state = DictateState.Idle(lastTyped = preview)
                }
            }

            override fun onError(error: Int) {
                // If the on-device recognizer fails before speech begins (e.g. its
                // offline model isn't downloaded), fall back to the default service.
                if (useOnDevice && !readyForSpeech) {
                    preferOnDevice = false
                    if (defaultAvailable) {
                        startRecognition(allowOnDevice = false)
                        return
                    }
                }
                if (latestPartial.isNotBlank() &&
                    (error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT)
                ) {
                    val joined = utteranceJoiner.next(latestPartial)
                    if (joined.isNotEmpty()) {
                        val preview = joined.trimStart()
                        state = DictateState.Typing(preview)
                        core.remoteText(pcId, joined, evenLate = true) { access ->
                            onStatus(access)
                            state = DictateState.Idle(lastTyped = preview)
                        }
                        return
                    }
                }
                state = when (error) {
                    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS ->
                        DictateState.Error(DictateError.PermissionNeeded)
                    SpeechRecognizer.ERROR_NO_MATCH,
                    SpeechRecognizer.ERROR_SPEECH_TIMEOUT ->
                        DictateState.Error(DictateError.NoSpeech)
                    SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED,
                    SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE,
                    SpeechRecognizer.ERROR_CANNOT_CHECK_SUPPORT ->
                        DictateState.Error(DictateError.NoRecognizer)
                    else ->
                        if (!readyForSpeech && error != SpeechRecognizer.ERROR_RECOGNIZER_BUSY) {
                            DictateState.Error(DictateError.NoRecognizer)
                        } else {
                            DictateState.Error(DictateError.Failed)
                        }
                }
            }

            override fun onEvent(eventType: Int, params: Bundle?) {}
        })

        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        }

        recognizer = sr
        state = DictateState.Listening(partial = "")
        runCatching {
            sr.startListening(intent)
        }.onFailure {
            destroyRecognizer()
            state = DictateState.Error(DictateError.NoRecognizer)
        }
    }

    fun stopRecognition() {
        val sr = recognizer
        if (sr != null) {
            runCatching { sr.stopListening() }
        } else if (state is DictateState.Listening) {
            state = DictateState.Idle()
        }
    }

    val permissionLauncher = rememberPermissionRequest { grants ->
        if (grants[Manifest.permission.RECORD_AUDIO] == true) {
            startRecognition()
        } else {
            state = DictateState.Error(DictateError.PermissionNeeded)
        }
    }

    val isListening = state is DictateState.Listening
    val isError = state is DictateState.Error

    val containerColor = when {
        isListening -> MaterialTheme.colorScheme.primaryContainer
        isError -> MaterialTheme.colorScheme.errorContainer
        else -> MaterialTheme.colorScheme.surfaceContainer
    }
    val contentColor = when {
        isListening -> MaterialTheme.colorScheme.onPrimaryContainer
        isError -> MaterialTheme.colorScheme.onErrorContainer
        else -> MaterialTheme.colorScheme.onSurface
    }

    Surface(
        shape = MaterialTheme.shapes.large,
        color = containerColor,
        contentColor = contentColor,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Column(modifier = Modifier.weight(1f)) {
                val statusText = when (val s = state) {
                    is DictateState.Idle -> if (s.lastTyped != null) {
                        stringResource(R.string.remote_dictate_typed, pcName, s.lastTyped)
                    } else {
                        stringResource(R.string.remote_dictate_hint, pcName)
                    }
                    is DictateState.Listening -> stringResource(R.string.remote_dictate_listening, pcName)
                    is DictateState.Typing -> stringResource(R.string.remote_dictate_typing, pcName)
                    is DictateState.Error -> when (s.kind) {
                        DictateError.NoRecognizer -> stringResource(R.string.remote_dictate_no_recognizer)
                        DictateError.PermissionNeeded -> stringResource(R.string.remote_dictate_permission_needed, pcName)
                        DictateError.NoSpeech -> stringResource(R.string.remote_dictate_no_speech)
                        DictateError.Failed -> stringResource(R.string.remote_dictate_error)
                    }
                }
                Text(
                    text = statusText,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 4,
                    overflow = TextOverflow.Ellipsis,
                )

                val partialOrTyping = when (val s = state) {
                    is DictateState.Listening -> s.partial
                    is DictateState.Typing -> s.text
                    else -> ""
                }
                if (partialOrTyping.isNotEmpty()) {
                    Spacer(Modifier.height(2.dp))
                    Text(
                        text = partialOrTyping,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // Dictate button: supports both tap to start/stop and hold to talk.
            val currentIsListening by rememberUpdatedState(isListening)
            val buttonBg = if (isListening) {
                MaterialTheme.colorScheme.primary
            } else {
                MaterialTheme.colorScheme.secondaryContainer
            }
            val buttonFg = if (isListening) {
                MaterialTheme.colorScheme.onPrimary
            } else {
                MaterialTheme.colorScheme.onSecondaryContainer
            }
            val dictateLabel = stringResource(
                if (isListening) R.string.remote_dictate_stop else R.string.remote_dictate,
            )

            Surface(
                shape = buttonShape(),
                color = buttonBg,
                contentColor = buttonFg,
                modifier = Modifier
                    .heightIn(min = 48.dp)
                    .semantics(mergeDescendants = true) {
                        role = Role.Button
                        contentDescription = dictateLabel
                        onClick(label = dictateLabel) {
                            if (currentIsListening) {
                                stopRecognition()
                            } else if (
                                ContextCompat.checkSelfPermission(
                                    context,
                                    Manifest.permission.RECORD_AUDIO,
                                ) == PackageManager.PERMISSION_GRANTED
                            ) {
                                startRecognition()
                            } else {
                                permissionLauncher.ask(Manifest.permission.RECORD_AUDIO)
                            }
                            true
                        }
                    }
                    .pointerInput(pcId) {
                        val holdThresholdMs = 350L
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false)
                            val downTime = SystemClock.uptimeMillis()
                            val wasListening = currentIsListening

                            if (wasListening) {
                                while (true) {
                                    val ev = awaitPointerEvent()
                                    if (ev.changes.none { it.pressed }) break
                                }
                                stopRecognition()
                            } else {
                                val hasPerm = ContextCompat.checkSelfPermission(
                                    context,
                                    Manifest.permission.RECORD_AUDIO,
                                ) == PackageManager.PERMISSION_GRANTED

                                if (!hasPerm) {
                                    while (true) {
                                        val ev = awaitPointerEvent()
                                        if (ev.changes.none { it.pressed }) break
                                    }
                                    permissionLauncher.ask(Manifest.permission.RECORD_AUDIO)
                                } else {
                                    startRecognition()
                                    while (true) {
                                        val ev = awaitPointerEvent()
                                        if (ev.changes.none { it.pressed }) break
                                    }
                                    val heldMs = SystemClock.uptimeMillis() - downTime
                                    if (heldMs >= holdThresholdMs) {
                                        stopRecognition()
                                    }
                                }
                            }
                        }
                    },
            ) {
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier.padding(horizontal = 16.dp),
                ) {
                    Text(
                        text = dictateLabel,
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}
