// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.SendButton.Box
import app.nectarlink.android.mirror.SendButton.Candidate
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class SendButtonTest {
    private val field = Box(0, 1800, 900, 1900)

    @Test
    fun `send ids are recognized and lookalikes aren't`() {
        assertTrue(SendButton.isSendId("com.whatsapp:id/send"))
        assertTrue(SendButton.isSendId("com.example:id/send_button"))
        assertTrue(SendButton.isSendId("com.example:id/composer_send"))
        assertFalse(SendButton.isSendId("com.example:id/sender_name"))
        assertFalse(SendButton.isSendId("com.example:id/resend_code"))
        assertFalse(SendButton.isSendId(null))
        assertFalse(SendButton.isSendId("send"))
    }

    @Test
    fun `send labels match whole words in the app's languages`() {
        assertTrue(SendButton.isSendLabel("Send"))
        assertTrue(SendButton.isSendLabel(" send message "))
        assertTrue(SendButton.isSendLabel("Enviar"))
        assertTrue(SendButton.isSendLabel("发送"))
        assertFalse(SendButton.isSendLabel("Send feedback"))
        assertFalse(SendButton.isSendLabel(null))
    }

    @Test
    fun `send labels cover the languages people chat in`() {
        listOf("Wyślij", "Отправить", "Надіслати", "送信", "보내기", "傳送", "Kirim", "إرسال", "שלח", "Invia", "Envoyer")
            .forEach { assertTrue(it, SendButton.isSendLabel(it)) }
    }

    @Test
    fun `chat apps' send ids are recognized`() {
        assertTrue(SendButton.isSendId("com.google.android.apps.messaging:id/send_message_button_icon"))
        assertTrue(SendButton.isSendId("org.thoughtcrime.securesms:id/send_button"))
        assertTrue(SendButton.isSendId("com.instagram.android:id/row_thread_composer_button_send"))
    }

    @Test
    fun `assist asks Android for view ids, or no send id is ever seen`() {
        // Without flagReportViewIds every node's id is null, and only a few labels matched (#1191).
        val config = File("src/main/res/xml/input_service.xml").readText()
        val flags = Regex("android:accessibilityFlags=\"([^\"]*)\"").find(config)?.groupValues?.get(1).orEmpty()
        assertTrue(flags, "flagReportViewIds" in flags.split('|'))
    }

    @Test
    fun `picks the enabled send button closest to the box`() {
        val far = Candidate(null, "Send", true, Box(800, 100, 900, 200))
        val near = Candidate("com.whatsapp:id/send", null, true, Box(910, 1810, 1000, 1890))
        val disabled = Candidate(null, "Send", false, Box(905, 1800, 990, 1900))
        val other = Candidate("com.whatsapp:id/camera", "Camera", true, Box(700, 1810, 790, 1890))
        assertEquals(near, SendButton.pick(field, listOf(far, disabled, other, near)))
    }

    @Test
    fun `ids that send something else aren't the send button`() {
        listOf(
            "send_voice", "send_audio_button", "voice_send", "send_photo", "send_money", "send_location",
            "send_gift", "send_feedback", "send_code", "send_again", "send_status", "send_time", "send_later",
        ).forEach { assertFalse(it, SendButton.isSendId("com.example:id/$it")) }
        listOf("send_btn", "btn_send", "fab_send", "send_container", "chat_send", "send_message")
            .forEach { assertTrue(it, SendButton.isSendId("com.example:id/$it")) }
    }

    @Test
    fun `a send button far from the box isn't pressed`() {
        // Enter in a search box at the top doesn't press a Send at the bottom.
        val far = Candidate("com.example:id/send", null, true, Box(910, 100, 1000, 180))
        assertNull(SendButton.pick(field, listOf(far)))
        val below = Candidate(null, "Send", true, Box(800, 1910, 900, 1990))
        assertEquals(below, SendButton.pick(field, listOf(far, below)))
    }

    @Test
    fun `a clickable row around the box isn't its send button`() {
        // Clicking the composer row itself would only swallow Enter.
        val row = Candidate("com.example:id/send_container", null, true, Box(0, 1780, 1080, 1920))
        val button = Candidate("com.example:id/send", null, true, Box(960, 1810, 1060, 1890))
        assertNull(SendButton.pick(field, listOf(row)))
        assertEquals(button, SendButton.pick(field, listOf(row, button)))
    }

    @Test
    fun `no send button means none is pressed`() {
        val other = Candidate("com.example:id/attach", "Attach", true, Box(910, 1810, 1000, 1890))
        assertNull(SendButton.pick(field, listOf(other)))
        assertNull(SendButton.pick(field, emptyList()))
    }
}
