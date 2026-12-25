// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.os.Looper
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.LooperMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
@LooperMode(LooperMode.Mode.PAUSED)
class InputQueueTest {
    @Test
    fun sendWaitsForTextAndKeepsEnterAheadOfTheNextWord() {
        // No focused field: both fallbacks record when Assist tries the action.
        val instance = InputService::class.java.getDeclaredField("instance").apply { isAccessible = true }
        val previous = instance.get(null)
        val actions = mutableListOf<String>()
        try {
            // A real context, so looking for the focused field finds none instead of crashing.
            instance.set(null, Robolectric.buildService(InputService::class.java).get())
            InputService.typeOr("one") { actions.add(it) }
            assertTrue(InputService.pressSend(null) { actions.add("enter") })
            InputService.typeOr("two") { actions.add(it) }
            assertTrue(actions.isEmpty())
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(listOf("one", "enter", "two"), actions)
        } finally {
            instance.set(null, previous)
        }
    }

    @Test
    fun typeOnOrRejectsDefaultDisplayAndQueuesAheadOfSend() {
        val instance = InputService::class.java.getDeclaredField("instance").apply { isAccessible = true }
        val previous = instance.get(null)
        val results = mutableListOf<InputService.DisplayTypeResult>()
        val actions = mutableListOf<String>()
        try {
            instance.set(null, null)
            InputService.typeOnOr(display = 5, text = "你好") { results.add(it) }
            assertEquals(listOf(InputService.DisplayTypeResult.UNAVAILABLE), results)

            instance.set(null, Robolectric.buildService(InputService::class.java).get())
            InputService.typeOnOr(display = 0, text = "你好") { results.add(it) }
            assertEquals(
                listOf(InputService.DisplayTypeResult.UNAVAILABLE, InputService.DisplayTypeResult.NO_FIELD),
                results,
            )

            InputService.typeOnOr(display = 5, text = "你好") { actions.add("text:$it") }
            assertTrue(InputService.pressSend(5) { actions.add("enter") })
            assertTrue(actions.isEmpty())
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(listOf("text:NO_FIELD", "enter"), actions)
        } finally {
            instance.set(null, previous)
        }
    }
}
