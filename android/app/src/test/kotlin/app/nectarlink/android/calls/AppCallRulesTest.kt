// SPDX-License-Identifier: GPL-3.0-or-later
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
        for (s in samples) {
            assertEquals(s.name, s.expected != null, isCall(s))
            if (s.expected != null) assertEquals(s.name, s.expected, phase(s))
        }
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
        // Buttons found only by where they sit aren't evidence.
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("✕", "✓")))
        assertFalse(AppCallRules.ringing(0, fullScreen = false, listOf("Hang up")))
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
