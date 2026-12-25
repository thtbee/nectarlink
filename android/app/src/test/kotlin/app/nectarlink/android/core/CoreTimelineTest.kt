// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import app.nectarlink.android.tasks.DeskTask
import app.nectarlink.android.tasks.DeskTaskStore
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** [CoreTimeline] after its run stopped: what's left over finds no node and changes nothing. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CoreTimelineTest {

    private val host = FakeCoreHost(RuntimeEnvironment.getApplication())
    private var clipboardReloads = 0
    private var queueReloads = 0
    private val timeline = CoreTimeline(
        host,
        refreshClipboardHistory = { clipboardReloads++ },
        refreshSendQueue = { queueReloads++ },
    )

    @Test
    fun reloadsFromAStoppedRunLeaveTheStateAndRevisionAlone() {
        val before = host.state.value

        timeline.refresh()
        timeline.requestReload()
        timeline.requestReload()
        timeline.setRetentionDays(30u)
        timeline.deleteEntry(7L)
        timeline.clear()
        host.settle()

        assertSame(before, host.state.value)
        assertEquals(0, host.stateUpdates)
        assertEquals(0, timeline.revision.value)
        assertEquals(emptyList<String>(), host.messages)
    }

    @Test
    fun chatsWithNoNodeRunningAnswerNothingAndSayNothing() = runBlocking {
        assertNull(timeline.chatEntries("pc", 20))
        assertFalse(timeline.sendChat("pc", "hi"))
        assertFalse(timeline.editChat("pc", "note", "hi again"))
        assertNull(timeline.queryPage(null, null, null, 0u, 100u))
        timeline.deleteChat("pc", "note")
        host.settle()

        // Each waited for a start in progress first, as Core's own code did.
        assertEquals(5, host.starts)
        assertEquals(emptyList<String>(), host.messages)
        assertEquals(emptySet<String>(), timeline.chatUnsupported.value)
    }

    @Test
    fun clearEverythingWithNoNodeStillEmptiesTheLocalListsAndSaysSo() {
        val tasks = DeskTaskStore.get(RuntimeEnvironment.getApplication())
        tasks.add("private")
        timeline.clearEverything()
        host.settle()

        assertEquals(emptyList<DeskTask>(), tasks.tasks.value)

        // The local caches and lists go even when the core's half can't run.
        assertEquals(1, clipboardReloads)
        assertEquals(1, queueReloads)
        assertEquals(0, timeline.revision.value)
        assertEquals(1, host.messages.size)
    }
}
