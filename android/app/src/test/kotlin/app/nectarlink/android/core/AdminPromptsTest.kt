// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.unlock.OwnerCheck
import app.nectarlink.core.Event
import app.nectarlink.core.NectarlinkNode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What this phone does with a PC's administrator prompt: which taps it lets out, and when. */
class AdminPromptsTest {
    private val sent = mutableListOf<suspend (NectarlinkNode) -> Unit>()
    private val prompts = AdminPrompts(remoteOp = { sent += it })

    private fun up(session: Byte = 1) = prompts.on(Event.SecureDesktopActive(PC, ByteArray(16) { session }, 1920u, 1080u))

    private fun picture(session: Byte = 1) =
        prompts.on(Event.SecureDesktopFrame(PC, ByteArray(16) { session }, 1280u, 720u, ByteArray(4)))

    private fun live(on: Boolean) = prompts.on(Event.SecureDesktopLive(PC, ByteArray(16) { 1 }, on))

    private fun shown(): AdminPrompt = checkNotNull(prompts.prompt.value)

    /** The check itself needs a finger, so nothing but [OwnerCheck.ask] can make one. */
    private fun owner(): OwnerCheck =
        OwnerCheck::class.java.getDeclaredConstructor().apply { isAccessible = true }.newInstance()

    @Test
    fun noTapLeavesThePhoneBeforeTheOwnerAllowedIt() {
        up()
        picture()
        prompts.tap(shown(), 0.5f, 0.5f)
        assertTrue(sent.isEmpty())

        // Allowing asks the core; until it agrees nothing changes.
        prompts.allow(shown(), owner())
        assertEquals(1, sent.size)
        assertFalse(shown().armed)
        prompts.tap(shown(), 0.5f, 0.5f)
        assertEquals(1, sent.size)

        prompts.allowed(shown())
        prompts.tap(shown(), 0.5f, 0.5f)
        assertEquals(2, sent.size)
    }

    @Test
    fun onlyTheCheckItselfCanSayItsTheOwner() {
        assertTrue(OwnerCheck::class.java.declaredConstructors.filterNot { it.isSynthetic }.all { java.lang.reflect.Modifier.isPrivate(it.modifiers) })
    }

    @Test
    fun aPictureThatStopsTakesControlAwayForGood() {
        up()
        picture()
        prompts.allowed(shown())
        live(false)
        assertFalse(shown().armed)
        prompts.tap(shown(), 0.5f, 0.5f)
        // It's back, but the owner has to show it's them again.
        live(true)
        assertFalse(shown().armed)
        prompts.tap(shown(), 0.5f, 0.5f)
        assertTrue(sent.isEmpty())
    }

    @Test
    fun allowingOnePromptSaysNothingAboutTheNext() {
        up(session = 1)
        val first = shown()
        prompts.allowed(first)
        up(session = 2)
        assertFalse(shown().armed)
        // The answer to the first comes late, and so does a tap on it.
        prompts.allowed(first)
        assertFalse(shown().armed)
        prompts.tap(first.copy(armed = true), 0.5f, 0.5f)
        // A picture and an end of the first don't touch the second either.
        picture(session = 1)
        assertNull(shown().picture)
        prompts.on(Event.SecureDesktopEnded(PC, ByteArray(16) { 1 }, "desktop_closed"))
        assertEquals(List(16) { 2.toByte() }, shown().session)
        assertTrue(sent.isEmpty())
    }

    @Test
    fun aTapBesideThePictureIsNoTap() {
        up()
        prompts.allowed(shown())
        for ((x, y) in listOf(-0.1f to 0.5f, 0.5f to 1.1f, Float.NaN to 0.5f)) prompts.tap(shown(), x, y)
        assertTrue(sent.isEmpty())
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
