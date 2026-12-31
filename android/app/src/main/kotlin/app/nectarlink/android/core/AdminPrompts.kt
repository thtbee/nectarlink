// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.util.Log
import app.nectarlink.android.unlock.YesKeys
import app.nectarlink.core.Event
import app.nectarlink.core.NectarlinkNode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext

/**
 * The administrator prompt that's up on [pcId], shown here. The phone can say Yes or No to it, once.
 * Nothing on the screen makes a Yes: the PC takes one only with a signature over [yesToSign], and
 * this phone's keystore makes that only for its owner's finger.
 */
internal data class AdminPrompt(
    val pcId: String,
    /** The PC's number for this prompt: each prompt has its own. */
    val session: List<Byte>,
    /** What a Yes to this prompt, and to no other, has to sign. */
    val yesToSign: List<Byte> = emptyList(),
    val picture: Picture? = null,
    /** The PC still sends. Without it the picture may be old, so nothing can be answered. */
    val live: Boolean = true,
    /** An answer is on its way to the PC. */
    val answered: Boolean = false,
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
    /** The owner went on to the code box. Until then the PC only asked, as any paired one can. */
    val opened: Boolean = false,
)

/** How the last [AdminCodeAsk] of [pcId] ended. */
internal data class AdminCodeResult(val pcId: String, val enrolled: Boolean, val reason: String)

/**
 * Windows' administrator prompts of paired PCs, answered on this phone (off until it's turned on
 * at the PC with a code). The PC's helper checks everything that counts; this keeps what the screen
 * shows. The touchpad, keys and the PC's own screen never go to a prompt.
 */
internal class AdminPrompts(
    private val keys: YesKeys,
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
            is Event.SecureDesktopActive -> _prompt.value =
                AdminPrompt(event.id, event.sessionId.toList(), event.yesToSign.toList())
            is Event.SecureDesktopFrame -> change(event.id, event.sessionId.toList()) {
                it.copy(picture = AdminPrompt.Picture(event.jpeg, event.width.toInt(), event.height.toInt()))
            }
            is Event.SecureDesktopLive -> change(event.id, event.sessionId.toList()) { it.copy(live = event.live) }
            is Event.SecureDesktopEnded -> change(event.id, event.sessionId.toList()) { null }
            is Event.SecureDesktopEnrollAsk -> {
                _codeResult.update { it?.takeIf { result -> result.pcId != event.id } }
                _codeAsks.update { asks ->
                    val before = asks.firstOrNull { it.pcId == event.id }
                    val ask = AdminCodeAsk(
                        event.id,
                        event.replacesPin,
                        event.retry,
                        attempt = (before?.attempt ?: 0) + 1,
                        opened = before?.opened == true,
                    )
                    if (before == null) asks + ask else asks.map { if (it.pcId == event.id) ask else it }
                }
            }
            is Event.SecureDesktopEnrollEnded -> {
                if (event.enrolled) keys.keep(event.id) else keys.drop(event.id)
                _codeAsks.update { asks -> asks.filterNot { it.pcId == event.id } }
                // Cancelled here: nothing more to say.
                if (event.reason != "cancelled") {
                    _codeResult.value = AdminCodeResult(event.id, event.enrolled, event.reason)
                }
            }
            else -> {}
        }
    }

    /** [pcId] isn't paired any more. */
    fun unpaired(pcId: String) {
        gone(pcId)
        keys.forget(pcId)
    }

    /** [pcId] is gone. */
    fun gone(pcId: String) {
        _prompt.update { it?.takeIf { prompt -> prompt.pcId != pcId } }
        _codeAsks.update { asks -> asks.filterNot { it.pcId == pcId } }
    }

    /**
     * Whether [shown] can be answered now: it's still the one that's up, its picture is there and
     * live, and it has no answer yet.
     */
    fun takesAnswer(shown: AdminPrompt): Boolean = _prompt.value?.let {
        it.pcId == shown.pcId && it.session == shown.session && it.picture != null && it.live && !it.answered
    } == true

    /** Yes to [prompt], with the [signature] over its [AdminPrompt.yesToSign] that a finger let through. */
    fun yes(prompt: AdminPrompt, signature: ByteArray) = answer(prompt, signature)

    fun no(prompt: AdminPrompt) = answer(prompt, null)

    private fun answer(prompt: AdminPrompt, yes: ByteArray?) {
        if (!takesAnswer(prompt)) return
        change(prompt.pcId, prompt.session) { it.copy(answered = true) }
        remoteOp { node ->
            runCatching { node.answerSecureDesktop(prompt.pcId, prompt.session.toByteArray(), yes) }.onFailure {
                notAnswered(prompt)
                Log.w(TAG, "the prompt wasn't answered", it)
            }
        }
    }

    /** The answer didn't leave this phone, so another one can be given. */
    internal fun notAnswered(prompt: AdminPrompt) = change(prompt.pcId, prompt.session) { it.copy(answered = false) }

    /** Leaves [prompt] to the PC. */
    fun stop(prompt: AdminPrompt) {
        change(prompt.pcId, prompt.session) { null }
        remoteOp { node -> runCatching { node.stopSecureDesktop(prompt.pcId, prompt.session.toByteArray()) } }
    }

    /** The owner goes on to [pcId]'s code. From here on no other device drives this phone, until the box closes. */
    fun openCode(pcId: String) {
        _codeAsks.update { asks -> asks.map { if (it.pcId == pcId) it.copy(opened = true) else it } }
        remoteOp { node ->
            runCatching { node.openSecureDesktopCode(pcId) }.onFailure { Log.w(TAG, "the PC isn't asking any more", it) }
        }
    }

    /** The code [pcId] shows was typed; its answer comes as another ask or a result. */
    fun submitCode(pcId: String, code: String) {
        setChecking(pcId, true)
        remoteOp { node ->
            val key = runCatching { withContext(Dispatchers.IO) { keys.make(pcId) } }.getOrElse {
                Log.w(TAG, "no key for administrator prompts", it)
                cancelCode(pcId)
                _codeResult.value = AdminCodeResult(pcId, enrolled = false, reason = "no_key")
                return@remoteOp
            }
            runCatching { node.submitSecureDesktopCode(pcId, code, key) }.onFailure {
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
