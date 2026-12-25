// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import app.nectarlink.core.CallPhase
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AppCallRulesTest {
    private val own = "app.nectarlink"
    private val dialers = setOf("com.google.android.dialer")

    /** A notification as the rules see it, with what it should mean. */
    private data class Sample(
        val name: String,
        val pkg: String,
        val category: String?,
        val callType: Int = AppCallRules.CALL_TYPE_NONE,
        val fullScreen: Boolean = false,
        val ongoing: Boolean = true,
        val titles: List<String> = emptyList(),
        val timer: Boolean = false,
        /** The phase it starts in, or `null` when it isn't a call at all. */
        val expected: CallPhase?,
    )

    private fun isCall(s: Sample) = AppCallRules.isAppCall(
        s.pkg, s.category, s.callType, s.fullScreen, s.ongoing, s.titles.size, s.timer, own, dialers,
    )

    private fun phase(s: Sample) =
        AppCallRules.phase(s.callType, s.timer, AppCallRules.ringing(s.callType, s.fullScreen, s.titles))

    private val samples = listOf(
        // Firefox and every browser built on its components (Fennec, Focus, IronFox,
        // Tor Browser) post these while a page records: CATEGORY_CALL, ongoing,
        // nothing else (#930).
        Sample("Fennec microphone", "org.mozilla.fennec_fdroid", "call", expected = null),
        Sample("Firefox microphone", "org.mozilla.firefox", "call", expected = null),
        Sample("Firefox camera", "org.mozilla.firefox", "call", expected = null),
        Sample("Firefox camera and microphone", "org.mozilla.firefox", "call", expected = null),
        // CallStyle (Android 12+).
        Sample(
            "WhatsApp ringing", "com.whatsapp", "call", AppCallRules.CALL_TYPE_INCOMING,
            fullScreen = true, titles = listOf("Decline", "Answer"), expected = CallPhase.RINGING,
        ),
        Sample(
            "WhatsApp answered", "com.whatsapp", "call", AppCallRules.CALL_TYPE_ONGOING,
            titles = listOf("Hang up"), timer = true, expected = CallPhase.ACTIVE,
        ),
        Sample(
            "Signal ringing", "org.thoughtcrime.securesms", "call", AppCallRules.CALL_TYPE_INCOMING,
            fullScreen = true, titles = listOf("Decline", "Answer"), expected = CallPhase.RINGING,
        ),
        Sample(
            "Signal outgoing", "org.thoughtcrime.securesms", "call", AppCallRules.CALL_TYPE_ONGOING,
            titles = listOf("Hang up"), expected = CallPhase.ACTIVE,
        ),
        // CallStyle counts without the category too.
        Sample(
            "Meet ringing", "com.google.android.apps.tachyon", null, AppCallRules.CALL_TYPE_INCOMING,
            fullScreen = true, titles = listOf("Decline", "Answer"), expected = CallPhase.RINGING,
        ),
        Sample(
            "Meet screening", "com.google.android.apps.tachyon", null, AppCallRules.CALL_TYPE_SCREENING,
            ongoing = false, expected = CallPhase.RINGING,
        ),
        // Without CallStyle: a full-screen intent rings it.
        Sample(
            "Telegram ringing", "org.telegram.messenger", "call",
            fullScreen = true, titles = listOf("Decline", "Answer"), expected = CallPhase.RINGING,
        ),
        Sample(
            "Telegram answered", "org.telegram.messenger", "call",
            titles = listOf("End call"), timer = true, expected = CallPhase.ACTIVE,
        ),
        // Outgoing, before the other side answers: no timer yet and nothing that
        // rang, so it never ends as a missed call.
        Sample(
            "Telegram calling", "org.telegram.messenger", "call",
            titles = listOf("End call"), expected = CallPhase.ACTIVE,
        ),
        // WhatsApp's own "Calling…" before the other side answers isn't CallStyle:
        // BigTextStyle in the call category, ongoing, a lone Hang up, no timer and
        // no full-screen intent (seen on WhatsApp 2.26.48, Android 16). Under 0.1.6
        // this showed on PCs as an incoming call to answer.
        Sample(
            "WhatsApp calling, without CallStyle", "com.whatsapp", "call",
            titles = listOf("Hang up"), expected = CallPhase.ACTIVE,
        ),
        Sample(
            "Legacy calling, unknown button", "com.example.voip", "call",
            titles = listOf("◼"), expected = CallPhase.ACTIVE,
        ),
        // Android 14+ took the full-screen intent away and flagged it.
        Sample(
            "Teams ringing, full screen denied", "com.microsoft.teams", "call",
            fullScreen = true, titles = listOf("Decline", "Accept"), expected = CallPhase.RINGING,
        ),
        Sample(
            "Teams ringing, full screen denied, not ongoing", "com.microsoft.teams", "call",
            fullScreen = true, ongoing = false, titles = listOf("Decline", "Accept"), expected = CallPhase.RINGING,
        ),
        Sample(
            "Teams answered", "com.microsoft.teams", "call",
            titles = listOf("Mute", "Hang up"), timer = true, expected = CallPhase.ACTIVE,
        ),
        // Ringing by its Answer button alone.
        Sample(
            "Legacy ringing, answer button", "com.example.voip", "call",
            titles = listOf("Rechazar", "Contestar"), expected = CallPhase.RINGING,
        ),
        // Decline and Answer in words the lists don't have: two buttons, none of them hangs up.
        Sample(
            "Legacy ringing, French", "com.example.voip", "call",
            titles = listOf("Refuser", "Répondre"), expected = CallPhase.RINGING,
        ),
        Sample(
            "Legacy ringing, German", "com.example.voip", "call",
            titles = listOf("Ablehnen", "Annehmen"), expected = CallPhase.RINGING,
        ),
        Sample(
            "Legacy ringing, German words not listed", "com.example.voip", "call",
            titles = listOf("Abweisen", "Rangehen"), expected = CallPhase.RINGING,
        ),
        Sample(
            "Legacy ringing, symbols", "com.example.voip", "call",
            titles = listOf("✕", "✓"), expected = CallPhase.RINGING,
        ),
        // Outgoing with two buttons: one hangs up, so it didn't ring.
        Sample(
            "Legacy calling, mute and hang up", "com.example.voip", "call",
            titles = listOf("Mute", "Hang up"), expected = CallPhase.ACTIVE,
        ),
        Sample(
            "Legacy calling, German", "com.example.voip", "call",
            titles = listOf("Stummschalten", "Auflegen"), expected = CallPhase.ACTIVE,
        ),
        // Under way without a timer, with in-call buttons only: not a ringing call.
        Sample(
            "Legacy in call, mute and speaker", "com.example.voip", "call",
            titles = listOf("Mute", "Speaker"), expected = CallPhase.ACTIVE,
        ),
        Sample(
            "Legacy in call, Japanese hang up", "com.example.voip", "call",
            titles = listOf("ミュート", "通話終了"), expected = CallPhase.ACTIVE,
        ),
        Sample(
            "Legacy in call, Polish hang up", "com.example.voip", "call",
            titles = listOf("Wycisz", "Rozłącz"), expected = CallPhase.ACTIVE,
        ),
        Sample(
            "Legacy in call, French", "com.example.voip", "call",
            titles = listOf("Haut-parleur", "Raccrocher"), expected = CallPhase.ACTIVE,
        ),
        // Decline, Message and Answer in words the lists don't have: rings, as it did before.
        Sample(
            "Legacy ringing, three unlisted buttons", "com.example.voip", "call",
            titles = listOf("Refuser", "Message", "Répondre"), expected = CallPhase.RINGING,
        ),
        // Three in-call buttons, one of them a listed hang-up word: under way.
        Sample(
            "Legacy in call, mute, speaker and end", "com.example.voip", "call",
            titles = listOf("Mute", "Speaker", "End call"), expected = CallPhase.ACTIVE,
        ),
        // A call timer alone, no buttons.
        Sample("Legacy answered, timer only", "com.example.voip", "call", timer = true, expected = CallPhase.ACTIVE),
        // Not calls.
        Sample(
            "WhatsApp missed-call notice", "com.whatsapp", "call",
            ongoing = false, titles = listOf("Call back"), expected = null,
        ),
        Sample("Not ongoing, no buttons", "com.example.voip", "call", ongoing = false, expected = null),
        Sample(
            "Navigation", "com.google.android.apps.maps", "navigation",
            titles = listOf("Exit", "Mute", "Overview"), timer = true, expected = null,
        ),
        Sample(
            "Music", "com.spotify.music", "transport",
            fullScreen = true, titles = listOf("Previous", "Pause", "Next"), expected = null,
        ),
        Sample("WhatsApp message", "com.whatsapp", "msg", titles = listOf("Reply"), expected = null),
    )

    @Test
    fun `call notifications from samples`() {
        // Every sample that comes out wrong, by name, rather than the first.
        val wrong = samples.filter { s ->
            isCall(s) != (s.expected != null) || (s.expected != null && phase(s) != s.expected)
        }.map { it.name }
        assertEquals(emptyList<String>(), wrong)
    }

    @Test
    fun `the phone's own calls are not app calls`() {
        assertFalse(AppCallRules.isAppCall("com.google.android.dialer", "call", 1, true, true, 2, false, own, dialers))
        assertFalse(AppCallRules.isAppCall("com.android.server.telecom", "call", 0, true, true, 2, false, own, dialers))
        assertFalse(AppCallRules.isAppCall("com.samsung.android.incallui", "call", 0, true, true, 2, false, own, dialers))
        assertFalse(AppCallRules.isAppCall(own, "call", 1, true, true, 2, false, own, dialers))
    }

    @Test
    fun `ringing needs a sign that it rang`() {
        assertTrue(AppCallRules.ringing(AppCallRules.CALL_TYPE_INCOMING, fullScreen = false, emptyList()))
        assertTrue(AppCallRules.ringing(AppCallRules.CALL_TYPE_SCREENING, fullScreen = false, emptyList()))
        assertFalse(AppCallRules.ringing(AppCallRules.CALL_TYPE_ONGOING, fullScreen = true, listOf("Answer")))
        assertTrue(AppCallRules.ringing(0, fullScreen = true, emptyList()))
        // An Answer button in any listed language.
        assertTrue(AppCallRules.ringing(0, fullScreen = false, listOf("Decline", "Answer")))
        assertTrue(AppCallRules.ringing(0, fullScreen = false, listOf("Ablehnen", "Annehmen")))
        assertTrue(AppCallRules.ringing(0, fullScreen = false, listOf("拒绝", "接听")))
        // Two or more buttons, none of them an in-call one, in any language.
        assertTrue(AppCallRules.ringing(0, fullScreen = false, listOf("✕", "✓")))
        assertTrue(AppCallRules.ringing(0, fullScreen = false, listOf("Refuser", "Répondre")))
        // One button, or one that hangs up: an outgoing or answered call.
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("Hang up")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("◼")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("Mute", "End call")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("静音", "挂断")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("Mute", "Speaker")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("Hold", "Keypad")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("Wycisz", "Rozłącz")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("スピーカー", "通話終了")))
        assertTrue(AppCallRules.ringing(0, fullScreen = false, listOf("✕", "✉", "✓")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("✕", "Mute", "✓")))
        // An Answer word rings however many buttons there are.
        assertTrue(AppCallRules.ringing(0, fullScreen = false, listOf("Decline", "Message", "Answer")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, emptyList()))
    }

    @Test
    fun `ringing or answered`() {
        assertEquals(CallPhase.RINGING, AppCallRules.phase(AppCallRules.CALL_TYPE_INCOMING, showsTimer = false, ringing = true))
        assertEquals(CallPhase.RINGING, AppCallRules.phase(AppCallRules.CALL_TYPE_SCREENING, showsTimer = false, ringing = true))
        assertEquals(CallPhase.ACTIVE, AppCallRules.phase(AppCallRules.CALL_TYPE_ONGOING, showsTimer = false, ringing = false))
        // Without CallStyle: answered once a timer runs, even if it still has its full-screen intent.
        assertEquals(CallPhase.RINGING, AppCallRules.phase(0, showsTimer = false, ringing = true))
        assertEquals(CallPhase.ACTIVE, AppCallRules.phase(0, showsTimer = true, ringing = true))
        // Nothing rang: outgoing or answered already, never ringing.
        assertEquals(CallPhase.ACTIVE, AppCallRules.phase(0, showsTimer = false, ringing = false))
    }

    @Test
    fun `buttons are found by their titles`() {
        val titles = listOf("Decline", "Answer")
        assertEquals(1, AppCallRules.answerIndex(titles))
        assertEquals(0, AppCallRules.endIndex(titles, ringing = true))
        // In another language, or answer first.
        val spanish = listOf("Contestar", "Rechazar")
        assertEquals(0, AppCallRules.answerIndex(spanish))
        assertEquals(1, AppCallRules.endIndex(spanish, ringing = true))
        assertEquals(1, AppCallRules.endIndex(listOf("Mute", "Hang up"), ringing = false))
        // Whole words: "Send" isn't "end".
        assertNull(AppCallRules.endIndex(listOf("Send", "Speaker"), ringing = false))
        assertEquals(1, AppCallRules.endIndex(listOf("静音", "挂断"), ringing = false))
    }

    @Test
    fun `unknown titles fall back to where the buttons usually are`() {
        val titles = listOf("✕", "✓")
        assertEquals(1, AppCallRules.answerIndex(titles))
        assertEquals(0, AppCallRules.endIndex(titles, ringing = true))
        // An answered call's only button ends it; with more, nothing's guessed.
        assertEquals(0, AppCallRules.endIndex(listOf("◼"), ringing = false))
        assertNull(AppCallRules.endIndex(listOf("A", "B"), ringing = false))
        assertNull(AppCallRules.answerIndex(listOf("Open")))
    }
}
