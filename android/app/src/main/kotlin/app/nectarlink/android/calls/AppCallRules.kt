// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import app.nectarlink.core.CallPhase

/**
 * What a call notification from another app (WhatsApp, Signal, Messenger...)
 * means (#434): whether it's a call at all, ringing or answered, and which
 * of its buttons answers it and which declines or ends it. Kept apart from
 * Android's types so it can be tested on its own.
 */
internal object AppCallRules {
    /** `Notification.EXTRA_CALL_TYPE` values (CallStyle, Android 12+). */
    const val CALL_TYPE_NONE = 0
    const val CALL_TYPE_INCOMING = 1
    const val CALL_TYPE_ONGOING = 2
    const val CALL_TYPE_SCREENING = 3

    /** `Notification.CATEGORY_CALL`. */
    private const val CATEGORY_CALL = "call"

    /** Packages that are the phone's own calls: [PhoneCalls] reports those already. */
    private val TELEPHONY = setOf("com.android.server.telecom", "com.android.phone")

    /** Whether a notification with this [category] and [callType] can be a call at all ([isAppCall]). */
    fun mayBeCall(category: String?, callType: Int): Boolean = callType != CALL_TYPE_NONE || category == CATEGORY_CALL

    /**
     * Whether a notification is a call in another app. The dialer's own
     * call notifications aren't: those calls reach PCs as phone calls.
     *
     * A call is CallStyle, or in the call category with real signs of a call:
     * a full-screen intent ([fullScreen], also when Android 14+ took it away
     * for want of permission), or ongoing with buttons or a call timer. The
     * category alone isn't enough (#930): Firefox-based browsers file their
     * ongoing "Microphone is on" notice under it, with no buttons or timer, and
     * a missed-call notice some apps file there isn't ongoing.
     */
    fun isAppCall(
        pkg: String,
        category: String?,
        callType: Int,
        fullScreen: Boolean,
        ongoing: Boolean,
        actionCount: Int,
        showsTimer: Boolean,
        own: String,
        dialers: Set<String>,
    ): Boolean {
        if (pkg == own || pkg in dialers || pkg in TELEPHONY || pkg.contains("incallui")) return false
        if (!mayBeCall(category, callType)) return false
        if (callType != CALL_TYPE_NONE) return true
        return fullScreen || (ongoing && (actionCount > 0 || showsTimer))
    }

    /**
     * Whether a call notification shows a ringing call: CallStyle says so,
     * or it rings over the lock screen (a full-screen intent), or one of its
     * buttons is called Answer, or it has two or more buttons and none of
     * them is an in-call one (Decline and Answer, or Decline, Message and
     * Answer, in a language the word lists don't have). In-call buttons are
     * hang up, mute, speaker, hold and keypad, so a call under way with Mute
     * and Speaker, or with a listed hang-up word, doesn't ring. A call with
     * no such sign never looks like one that rang, and can't end as a missed
     * call. [phase] decides on a running timer first.
     *
     * Unknown words stay a guess: a connected call without a timer whose two
     * or more buttons are all in words none of the lists have still rings
     * here, as every call without CallStyle or a timer did before (#930).
     */
    fun ringing(callType: Int, fullScreen: Boolean, titles: List<String>): Boolean = when (callType) {
        CALL_TYPE_INCOMING, CALL_TYPE_SCREENING -> true
        CALL_TYPE_NONE -> fullScreen ||
            titles.any { matches(it, ANSWER) } ||
            (titles.size >= 2 && titles.none { matches(it, HANG_UP) || matches(it, IN_CALL) })
        else -> false
    }

    /**
     * Ringing or answered. CallStyle says so; other call notifications show
     * a running timer once the call is answered, and without one they ring
     * only with [ringing]'s signs (else it's outgoing, or answered already).
     */
    fun phase(callType: Int, showsTimer: Boolean, ringing: Boolean): CallPhase = when (callType) {
        CALL_TYPE_INCOMING, CALL_TYPE_SCREENING -> CallPhase.RINGING
        CALL_TYPE_ONGOING -> CallPhase.ACTIVE
        else -> if (showsTimer || !ringing) CallPhase.ACTIVE else CallPhase.RINGING
    }

    /** A word to look for in a button's title: as a whole word, so "end" isn't found in "Send"; in scripts without spaces (Chinese) anywhere. */
    private class Word(private val text: String) {
        private val whole =
            if (text.all { it.code < 0x2E80 }) Regex("(^|[^\\p{L}])" + Regex.escape(text) + "($|[^\\p{L}])") else null

        fun isIn(title: String): Boolean = whole?.containsMatchIn(title) ?: title.contains(text)
    }

    private fun words(vararg words: String): List<Word> = words.map(::Word)

    private val ANSWER = words(
        "answer", "accept", "pick up", "aceptar", "contestar", "responder", "atender", "annehmen",
        "принять", "ответить", "yanıtla", "cevapla", "kabul", "trả lời", "nghe", "接听", "接受",
    )
    private val END = words(
        "decline", "reject", "hang up", "end", "dismiss", "ignore", "rechazar", "colgar", "recusar",
        "desligar", "encerrar", "ablehnen", "auflegen", "beenden", "отклонить", "завершить", "сбросить",
        "reddet", "kapat", "từ chối", "kết thúc", "拒绝", "挂断", "结束",
        "raccrocher", "rozłącz", "zakończ", "riattacca", "terminar", "завершити", "akhiri", "通話終了", "終了",
    )
    /** The [END] words that end a call under way, not decline a ringing one. */
    private val HANG_UP = words(
        "hang up", "end", "colgar", "desligar", "encerrar", "auflegen", "beenden", "завершить",
        "kapat", "kết thúc", "挂断", "结束",
        "raccrocher", "rozłącz", "zakończ", "riattacca", "terminar", "завершити", "akhiri", "通話終了", "終了",
    )
    /** Other buttons only a call under way shows: mute, speaker, hold, keypad. */
    private val IN_CALL = words(
        "mute", "unmute", "speaker", "hold", "keypad",
        "silenciar", "altavoz", "alto-falante", "stummschalten", "lautsprecher", "halten",
        "muet", "haut-parleur", "wycisz", "głośnik", "без звука", "динамик", "динамік",
        "sessiz", "hoparlör", "tắt tiếng", "loa", "bisukan",
        "ミュート", "スピーカー", "保留", "静音", "免提", "扬声器",
    )

    private fun matches(title: String, words: List<Word>): Boolean {
        val t = title.lowercase()
        return words.any { it.isIn(t) }
    }

    /**
     * The button that answers a ringing call, for a notification without
     * CallStyle's: by its title, else the last of two or more (these apps
     * put Decline first and Answer last).
     */
    fun answerIndex(titles: List<String>): Int? =
        titles.indexOfFirst { matches(it, ANSWER) }.takeIf { it >= 0 }
            ?: titles.lastIndex.takeIf { titles.size >= 2 }

    /**
     * The button that declines a ringing call or ends an answered one: by its
     * title, else the first of a ringing call's two or more, or an answered
     * call's only button.
     */
    fun endIndex(titles: List<String>, ringing: Boolean): Int? {
        val answer = if (ringing) answerIndex(titles) else null
        titles.indices.firstOrNull { it != answer && matches(titles[it], END) }?.let { return it }
        return when {
            ringing && titles.size >= 2 -> 0.takeIf { it != answer }
            !ringing && titles.size == 1 -> 0
            else -> null
        }
    }
}
