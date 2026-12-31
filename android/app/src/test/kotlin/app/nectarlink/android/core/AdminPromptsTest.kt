// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.unlock.YesKeys
import app.nectarlink.core.Event
import app.nectarlink.core.NectarlinkNode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What this phone does with a PC's administrator prompt: when an answer leaves it, and for which one. */
class AdminPromptsTest {
    private val sent = mutableListOf<suspend (NectarlinkNode) -> Unit>()
    private val keyCalls = mutableListOf<String>()
    private val prompts = AdminPrompts(
        object : YesKeys {
            override fun make(pcId: String) = ByteArray(65).also { keyCalls += "make $pcId" }
            override fun keep(pcId: String) { keyCalls += "keep $pcId" }
            override fun drop(pcId: String) { keyCalls += "drop $pcId" }
            override fun forget(pcId: String) { keyCalls += "forget $pcId" }
        },
        remoteOp = { sent += it },
    )

    private fun up(session: Byte = 1) = prompts.on(Event.SecureDesktopActive(PC, ByteArray(16) { session }, 1920u, 1080u, ByteArray(8) { session }))

    private fun picture(session: Byte = 1) =
        prompts.on(Event.SecureDesktopFrame(PC, ByteArray(16) { session }, 1280u, 720u, ByteArray(4)))

    private fun live(on: Boolean) = prompts.on(Event.SecureDesktopLive(PC, ByteArray(16) { 1 }, on))

    private fun shown(): AdminPrompt = checkNotNull(prompts.prompt.value)

    @Test
    fun oneAnswerLeavesThePhoneAndOnlyWithALivePicture() {
        up()
        prompts.no(shown())
        assertTrue("nothing to see yet", sent.isEmpty())
        picture()
        live(false)
        prompts.yes(shown(), ByteArray(70))
        assertTrue("the picture may be old", sent.isEmpty())

        live(true)
        prompts.yes(shown(), ByteArray(70))
        assertEquals(1, sent.size)
        assertTrue(shown().answered)
        prompts.no(shown())
        prompts.yes(shown(), ByteArray(70))
        assertEquals("one is enough", 1, sent.size)

        // It didn't get out: the owner can answer again.
        prompts.notAnswered(shown())
        prompts.no(shown())
        assertEquals(2, sent.size)
    }

    @Test
    fun anAnswerIsOnlyForThePromptItWasGivenTo() {
        up(session = 1)
        picture(session = 1)
        val first = shown()
        up(session = 2)
        picture(session = 2)
        assertEquals("each has its own to sign", List(8) { 2.toByte() }, shown().yesToSign)
        // The finger was for the first, which went meanwhile.
        prompts.yes(first, ByteArray(70))
        prompts.no(first)
        assertTrue(sent.isEmpty())
        assertFalse(shown().answered)
        // A picture and an end of the first don't touch the second either.
        prompts.on(Event.SecureDesktopEnded(PC, ByteArray(16) { 1 }, "desktop_closed"))
        assertEquals(List(16) { 2.toByte() }, shown().session)
    }

    @Test
    fun aKeyIsKeptOnlyOnceThePcTookIt() {
        prompts.on(Event.SecureDesktopEnrollAsk(PC, false, false))
        prompts.on(Event.SecureDesktopEnrollEnded(PC, false, "code_mismatch"))
        prompts.on(Event.SecureDesktopEnrollEnded(PC, true, ""))
        prompts.gone(PC)
        prompts.unpaired(PC)
        assertEquals(listOf("drop pc", "keep pc", "forget pc"), keyCalls)
    }

    @Test
    fun aPcThatAsksOpensNoCodeBoxByItself() {
        prompts.on(Event.SecureDesktopEnrollAsk(PC, false, false))
        assertFalse(prompts.codeAsks.value.single().opened)
        assertTrue(sent.isEmpty())
        prompts.openCode(PC)
        assertTrue(prompts.codeAsks.value.single().opened)
        assertEquals("the core refuses other devices from here on", 1, sent.size)
        // The next code of the same setup needs no second yes.
        prompts.on(Event.SecureDesktopEnrollAsk(PC, false, true))
        assertTrue(prompts.codeAsks.value.single().opened)
    }

    @Test
    fun aPcThatsGoneTakesItsPromptAndCodeAlong() {
        up()
        prompts.on(Event.SecureDesktopEnrollAsk(PC, false, false))
        prompts.gone(OTHER)
        assertEquals(PC, shown().pcId)
        prompts.gone(PC)
        assertNull(prompts.prompt.value)
        assertTrue(prompts.codeAsks.value.isEmpty())
    }

    @Test
    fun aNewCodeOpensTheFieldAgainAndCancellingSaysNothingMore() {
        prompts.on(Event.SecureDesktopEnrollAsk(PC, false, false))
        prompts.on(Event.SecureDesktopEnrollAsk(OTHER, true, false))
        prompts.submitCode(PC, "123456")
        assertTrue(prompts.codeAsks.value.first().checking)
        assertFalse(prompts.codeAsks.value.last().checking)

        prompts.on(Event.SecureDesktopEnrollAsk(PC, false, true))
        assertEquals(listOf(AdminCodeAsk(PC, replacesPin = false, retry = true, attempt = 2), AdminCodeAsk(OTHER, true, false)), prompts.codeAsks.value)

        prompts.on(Event.SecureDesktopEnrollEnded(PC, false, "cancelled"))
        assertNull(prompts.codeResult.value)
        prompts.on(Event.SecureDesktopEnrollEnded(OTHER, true, ""))
        assertEquals(AdminCodeResult(OTHER, true, ""), prompts.codeResult.value)
        assertTrue(prompts.codeAsks.value.isEmpty())
    }

    private companion object {
        const val PC = "pc"
        const val OTHER = "other"
    }
}
