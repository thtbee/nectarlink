// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** An app window takes over what its app has open on the phone, and gives it back. */
class OpenOnPhoneTest {
    /** A phone's displays, the front task first on each. */
    private class Phone(vararg onScreen: OpenOnPhone.Task) : OpenOnPhone.Tasks {
        val displays = mutableMapOf<Int, MutableList<OpenOnPhone.Task>>(PHONE to onScreen.toMutableList(), WINDOW to mutableListOf())
        val ended = mutableListOf<Int>()
        /** Android refuses to move anything. */
        var stuck = false
        var tells = true

        override fun on(display: Int): List<OpenOnPhone.Task>? = displays[display]?.toList().takeIf { tells }

        override fun move(task: Int, display: Int) {
            if (stuck) return
            val moved = taskOf(task) ?: return
            displays.values.forEach { it.remove(moved) }
            displays.getValue(display).add(0, moved)
        }

        override fun toFront(task: Int) {
            val on = displays.values.first { all -> all.any { it.id == task } }
            val front = on.first { it.id == task }
            on.remove(front)
            on.add(0, front)
        }

        override fun remove(task: Int) {
            ended += task
            displays.values.forEach { all -> all.removeAll { it.id == task } }
        }

        fun ids(display: Int) = displays.getValue(display).map { it.id }
        private fun taskOf(id: Int) = displays.values.flatten().firstOrNull { it.id == id }
    }

    private fun home(visible: Boolean = false) =
        OpenOnPhone.Task(1, "com.example.home", 0, ofApp = false, visible = visible, inside = setOf(1))

    private fun chat(id: Int = 12, userId: Int = 0, visible: Boolean = false) =
        OpenOnPhone.Task(id, CHAT, userId, visible = visible, inside = setOf(id))

    private fun maps(visible: Boolean = false) = OpenOnPhone.Task(20, "com.example.maps", 0, visible = visible, inside = setOf(20))

    private fun chatOn(phone: Phone, userId: Int = 0, waitMs: Long = 0) = OpenOnPhone(CHAT, userId, phone, waitMs)

    @Test
    fun aWindowTakesTheAppOverAndGivesItBackBehindWhatThePhoneShows() {
        val phone = Phone(chat(visible = true), home())
        val window = chatOn(phone)
        assertEquals(12, window.find())
        window.note()
        assertTrue(window.take(12, WINDOW))
        assertEquals(listOf(12), phone.ids(WINDOW))

        // Someone uses maps on the phone by the time the window closes.
        phone.displays.getValue(PHONE).add(0, maps(visible = true))
        window.giveBack(WINDOW, endOthers = true)
        assertEquals("maps stays in front", listOf(20, 12, 1), phone.ids(PHONE))
        assertTrue(phone.ended.isEmpty())
    }

    /** Nothing is visible on a phone that sleeps: it wakes to what it had. */
    @Test
    fun aSleepingPhoneWakesToWhatItShowed() {
        val phone = Phone(home(), chat())
        val window = chatOn(phone)
        window.note()
        window.take(12, WINDOW)
        window.giveBack(WINDOW, endOthers = true)
        assertEquals(listOf(1, 12), phone.ids(PHONE))
    }

    @Test
    fun whatTheAppOpenedInTheWindowEndsWithIt() {
        val phone = Phone(home(visible = true), chat())
        val window = chatOn(phone)
        window.note()
        window.take(12, WINDOW)
        phone.displays.getValue(WINDOW).add(0, maps(visible = true))
        window.giveBack(WINDOW, endOthers = true)
        assertEquals(listOf(20), phone.ended)
        assertEquals(listOf(1, 12), phone.ids(PHONE))
    }

    /** An app with only one copy comes over with any window. The window's own copy of another ends with its display. */
    @Test
    fun anyWindowGivesBackWhatCameFromThePhone() {
        val phone = Phone(home(visible = true), chat())
        val window = chatOn(phone)
        window.note()
        // Android moved it as the window started it.
        phone.move(12, WINDOW)
        phone.displays.getValue(WINDOW).add(chat(id = 30))
        window.giveBack(WINDOW, endOthers = false)
        assertEquals(listOf(1, 12), phone.ids(PHONE))
        assertEquals("Android ends this one", listOf(30), phone.ids(WINDOW))
        assertTrue(phone.ended.isEmpty())
    }

    /** It was opened on the phone meanwhile, which moved it there: nothing is left to give back. */
    @Test
    fun anAppTheUserTookBackStaysInFront() {
        val phone = Phone(home(visible = true), chat())
        val window = chatOn(phone)
        window.note()
        window.take(12, WINDOW)
        phone.move(12, PHONE)
        window.giveBack(WINDOW, endOthers = true)
        assertEquals(listOf(12, 1), phone.ids(PHONE))
    }

    @Test
    fun onlyAWholeTaskOfTheAppItselfIsTakenOver() {
        fun finds(vararg tasks: OpenOnPhone.Task, userId: Int = 0) = chatOn(Phone(*tasks), userId).find()
        assertNull("nothing open", finds(home(), maps()))
        assertNull("the work profile's", finds(chat(userId = 10)))
        assertEquals(12, finds(chat(id = 11), chat(userId = 10), userId = 10))
        assertEquals("the one used last", 11, finds(chat(id = 11), chat()))
        assertNull("a home screen", finds(OpenOnPhone.Task(12, CHAT, 0, ofApp = false)))
        assertNull("picture-in-picture", finds(OpenOnPhone.Task(12, CHAT, 0, pinned = true, fullScreen = false)))
        assertNull("a floating window", finds(OpenOnPhone.Task(12, CHAT, 0, fullScreen = false)))
        assertNull("split screen", finds(OpenOnPhone.Task(12, CHAT, 0, inside = setOf(13, 14))))
        assertNull("Android can't tell", chatOn(Phone(chat()).apply { tells = false }).find())
    }

    @Test
    fun anAppThatDoesntMoveIsStartedInstead() {
        val phone = Phone(chat(visible = true)).apply { stuck = true }
        val window = chatOn(phone)
        window.note()
        assertFalse(window.take(12, WINDOW))
        window.giveBack(WINDOW, endOthers = true)
        assertEquals(listOf(12), phone.ids(PHONE))
    }

    @Test
    fun inFrontIsWhatThePhonesOwnScreenShows() {
        assertTrue(chatOn(Phone(chat(visible = true), home())).inFront())
        assertFalse("behind the home screen", chatOn(Phone(home(visible = true), chat())).inFront())
        assertFalse("the work profile's", chatOn(Phone(chat(visible = true, userId = 10))).inFront())
        assertFalse("in a window", chatOn(Phone(home(visible = true)).apply { displays.getValue(WINDOW).add(chat(visible = true)) }).inFront())
        assertFalse(chatOn(Phone(chat(visible = true)).apply { tells = false }).inFront())
    }

    /** The PC starts the app anew for another display: the new window waits until the old one gave it back. */
    @Test
    fun theNextWindowWaitsUntilTheAppIsBack() {
        val phone = Phone(home(visible = true), chat())
        val first = chatOn(phone)
        first.note()
        first.take(12, WINDOW)
        assertNull("not for good", chatOn(phone).find())

        var found: Int? = null
        val next = thread { found = chatOn(phone, waitMs = 10_000).find() }
        val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (next.state != Thread.State.TIMED_WAITING && System.nanoTime() < until) Thread.sleep(5)
        first.giveBack(WINDOW, endOthers = true)
        next.join(5_000)
        assertEquals(12, found)
    }

    private companion object {
        const val PHONE = 0
        const val WINDOW = 7
        const val CHAT = "com.example.chat"
    }
}
