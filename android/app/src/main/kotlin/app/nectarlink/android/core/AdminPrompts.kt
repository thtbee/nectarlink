// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.util.Log
import app.nectarlink.android.unlock.OwnerCheck
import app.nectarlink.core.Event
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.SecureDesktopInputEvent
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/**
 * The administrator prompt that's up on [pcId], shown here. It takes taps only while it's
 * [armed]: once the phone's owner showed it's them, until it closes or the picture stops.
 */
internal data class AdminPrompt(
    val pcId: String,
    /** The PC's number for this prompt: each prompt has its own. */
    val session: List<Byte>,
    val picture: Picture? = null,
    /** The PC still sends. Without it the picture may be old, so nothing can be tapped. */
    val live: Boolean = true,
    val armed: Boolean = false,
) {
    /** A JPEG of the PC's screen with the prompt on it. */
    class Picture(val jpeg: ByteArray, val width: Int, val height: Int)
}

/** [pcId] shows a code that lets this phone answer its administrator prompts, and waits for it here. */
internal data class AdminCodeAsk(
    val pcId: String,
    /** This phone already trusts another key for that PC: going on replaces it. */
    val replacesPin: Boolean,
    /** The last code didn't match; the PC shows a new one. */
    val retry: Boolean,
    /** The code was sent and the phone waits for the PC. */
    val checking: Boolean = false,
    /** Counts the PC's codes, so each new one opens an empty field. */
    val attempt: Int = 1,
)

/** How the last [AdminCodeAsk] of [pcId] ended. */
internal data class AdminCodeResult(val pcId: String, val enrolled: Boolean, val reason: String)

/**
 * Windows' administrator prompts of paired PCs, answered on this phone (off until it's turned on
 * at the PC with a code). The core and the PC's helper check everything that counts; this keeps
 * what the screen shows, and sends taps on that picture only. The touchpad, keys and the PC's own
 * screen never go to a prompt.
 */
internal class AdminPrompts(
    /** Core's ordered remote-input queue (dropped while no node runs). */
    private val remoteOp: (suspend (NectarlinkNode) -> Unit) -> Unit,
) {
    private val _prompt = MutableStateFlow<AdminPrompt?>(null)
    val prompt: StateFlow<AdminPrompt?> = _prompt.asStateFlow()

    private val _codeAsks = MutableStateFlow<List<AdminCodeAsk>>(emptyList())

    /** Every PC that waits for its code right now, oldest first. */
    val codeAsks: StateFlow<List<AdminCodeAsk>> = _codeAsks.asStateFlow()

    private val _codeResult = MutableStateFlow<AdminCodeResult?>(null)
    val codeResult: StateFlow<AdminCodeResult?> = _codeResult.asStateFlow()

    private fun change(pcId: String, session: List<Byte>, to: (AdminPrompt) -> AdminPrompt?) =
        _prompt.update { if (it?.pcId == pcId && it.session == session) to(it) else it }

    /** What the core says about prompts and codes; any other event is left alone. */
    fun on(event: Event) {
        when (event) {
            is Event.SecureDesktopActive -> _prompt.value = AdminPrompt(event.id, event.sessionId.toList())
            is Event.SecureDesktopFrame -> change(event.id, event.sessionId.toList()) {
                it.copy(picture = AdminPrompt.Picture(event.jpeg, event.width.toInt(), event.height.toInt()))
            }
            // Gone quiet: the core took control back, so the owner has to show it's them again.
            is Event.SecureDesktopLive -> change(event.id, event.sessionId.toList()) {
                it.copy(live = event.live, armed = it.armed && event.live)
            }
            is Event.SecureDesktopEnded -> change(event.id, event.sessionId.toList()) { null }
            is Event.SecureDesktopEnrollAsk -> {
                _codeResult.update { it?.takeIf { result -> result.pcId != event.id } }
                _codeAsks.update { asks ->
                    val before = asks.firstOrNull { it.pcId == event.id }
                    val ask = AdminCodeAsk(event.id, event.replacesPin, event.retry, attempt = (before?.attempt ?: 0) + 1)
                    if (before == null) asks + ask else asks.map { if (it.pcId == event.id) ask else it }
                }
            }
            is Event.SecureDesktopEnrollEnded -> {
                _codeAsks.update { asks -> asks.filterNot { it.pcId == event.id } }
                // Cancelled here: nothing more to say.
                if (event.reason != "cancelled") {
                    _codeResult.value = AdminCodeResult(event.id, event.enrolled, event.reason)
                }
            }
            else -> {}
        }
    }

    /** [pcId] is gone, or isn't paired any more. */
    fun gone(pcId: String) {
        _prompt.update { it?.takeIf { prompt -> prompt.pcId != pcId } }
        _codeAsks.update { asks -> asks.filterNot { it.pcId == pcId } }
    }

    /** Lets taps through to [prompt]. Only with [owner], which the phone's fingerprint or face check gives. */
    fun allow(prompt: AdminPrompt, @Suppress("UNUSED_PARAMETER") owner: OwnerCheck) = remoteOp { node ->
        runCatching { node.armSecureDesktop(prompt.pcId, prompt.session.toByteArray()) }
            .onSuccess { allowed(prompt) }
            .onFailure { Log.w(TAG, "the prompt can't be answered", it) }
    }

    /** The core took it: from here on taps count. */
    internal fun allowed(prompt: AdminPrompt) = change(prompt.pcId, prompt.session) { it.copy(armed = it.live) }

    /** Clicks at ([x], [y]) of the picture, each from 0 to 1. Not unless the prompt on screen now takes taps. */
    fun tap(prompt: AdminPrompt, x: Float, y: Float) {
        if (!takesTaps(prompt) || x !in 0f..1f || y !in 0f..1f) return
        remoteOp { node ->
            runCatching {
                node.sendSecureDesktopInput(prompt.pcId, prompt.session.toByteArray(), SecureDesktopInputEvent.Tap(x, y, "left"))
            }.onFailure { Log.w(TAG, "the tap wasn't sent", it) }
        }
    }

    private fun takesTaps(shown: AdminPrompt): Boolean =
        _prompt.value?.let { it.pcId == shown.pcId && it.session == shown.session && it.armed && it.live } == true

    /** Leaves [prompt] to the PC. */
    fun stop(prompt: AdminPrompt) {
        change(prompt.pcId, prompt.session) { null }
        remoteOp { node -> runCatching { node.stopSecureDesktop(prompt.pcId, prompt.session.toByteArray()) } }
    }

    /** The code [pcId] shows was typed; its answer comes as another ask or a result. */
    fun submitCode(pcId: String, code: String) {
        setChecking(pcId, true)
        remoteOp { node ->
            runCatching { node.submitSecureDesktopCode(pcId, code) }.onFailure {
                // It isn't asking any more, or it's away: the field opens again until the core says so.
                setChecking(pcId, false)
                Log.w(TAG, "the code wasn't sent", it)
            }
        }
    }

    private fun setChecking(pcId: String, on: Boolean) =
        _codeAsks.update { asks -> asks.map { if (it.pcId == pcId) it.copy(checking = on) else it } }

    fun cancelCode(pcId: String) {
        _codeAsks.update { asks -> asks.filterNot { it.pcId == pcId } }
        remoteOp { node -> runCatching { node.cancelSecureDesktopEnroll(pcId) } }
    }

    fun dismissResult() {
        _codeResult.value = null
    }

    private companion object {
        const val TAG = "Nectarlink"
    }
}
