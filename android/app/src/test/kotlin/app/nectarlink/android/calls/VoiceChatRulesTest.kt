// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VoiceChatRulesTest {
    private val packages = mapOf(
        10_100 to listOf("com.example.party"),
        10_101 to listOf("app.nectarlink"),
        10_102 to listOf("com.example.zeta", "com.example.alpha"),
    )

    private fun chats(vararg uids: Int) = VoiceChatRules.chats(
        uids.toList(),
        packagesOf = { packages[it].orEmpty() },
        nameOf = { it.substringAfterLast('.') },
        own = "app.nectarlink",
    )

    @Test
    fun offersEachPlayingAppOnceWithoutNectarLinkOrUnknownUids() {
        assertEquals(
            listOf(
                VoiceChatRules.Chat(10_100, "com.example.party", "party"),
                VoiceChatRules.Chat(10_102, "com.example.alpha", "alpha"),
            ),
            chats(10_100, 10_101, 10_102, 10_999),
        )
    }

    @Test
    fun namesAreMadeFitToSendAndTheListIsCapped() {
        assertEquals("Party Chat", VoiceChatRules.label("Party\nChat\t", "com.example.party"))
        assertEquals("com.example.party", VoiceChatRules.label(" \n ", "com.example.party"))
        val long = VoiceChatRules.label("é".repeat(200), "com.example.party")
        assertTrue(long.toByteArray(Charsets.UTF_8).size <= VoiceChatRules.MAX_NAME_BYTES)
        assertEquals(128, long.length)
        val many = VoiceChatRules.chats(
            (1..20).toList(),
            packagesOf = { listOf("com.example.app$it") },
            nameOf = { it },
            own = "app.nectarlink",
        )
        assertEquals(VoiceChatRules.MAX_APPS, many.size)
    }

    @Test
    fun onlyAnAppSeenInAVoiceChatMayBeTaken() {
        assertTrue(VoiceChatRules.mayTake(10_100, listOf(10_100)))
        assertFalse(VoiceChatRules.mayTake(10_100, listOf(10_102)))
        assertFalse(VoiceChatRules.mayTake(10_100, emptyList()))
        assertFalse(VoiceChatRules.mayTake(10_100, null))
    }

    @Test
    fun anAppHasLeftOnlyAfterTheWholeGrace() {
        val watch = VoiceChatRules.LeftWatch(graceMs = 1_000)
        assertFalse(watch.left(playing = true, now = 0))
        assertFalse(watch.left(playing = false, now = 100))
        assertFalse(watch.left(playing = false, now = 1_099))
        assertTrue(watch.left(playing = false, now = 1_100))
    }

    @Test
    fun aGapThatEndsStartsTheGraceAgainAndNoAnswerChangesNothing() {
        val watch = VoiceChatRules.LeftWatch(graceMs = 1_000)
        assertFalse(watch.left(playing = false, now = 0))
        assertFalse(watch.left(playing = null, now = 500))
        assertFalse(watch.left(playing = true, now = 900))
        assertFalse(watch.left(playing = false, now = 1_500))
        assertFalse(watch.left(playing = null, now = 2_400))
        assertTrue(watch.left(playing = null, now = 2_500))
    }
}
