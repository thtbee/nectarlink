// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.diag

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class AnrTraceTest {
    // Shaped like the dump Android keeps with an ANR exit record.
    private val dump = """
        Subject: Input dispatching timed out (8ac0d1 app.nectarlink.android/app.nectarlink.android.ui.MainActivity is not responding. Waited 5001ms for MotionEvent)

        ----- pid 12345 at 2026-12-03 06:34:00.123456789+0000 -----
        Cmd line: app.nectarlink.android
        Build fingerprint: 'Xiaomi/aurora/aurora:15/AQ3A.240912.001/OS2.0.1.0:user/release-keys'

        DALVIK THREADS (3):
        "main" prio=5 tid=1 Blocked
          | group="main" sCount=1 ucsCount=0 flags=1 obj=0x72a1b2c8 self=0xb400007a1c2d3e40
          | sysTid=12345 nice=-10 cgrp=top-app sched=0/0 handle=0x7b2c3d4e50
          native: #00 pc 000000000004c8cc  /apex/com.android.runtime/lib64/bionic/libc.so (syscall+28)
          at app.nectarlink.android.files.Index.lookup(Index.kt:88)
          - waiting to lock <0x0abc1234> (a java.lang.Object) held by thread 23
          at app.nectarlink.android.files.Index.lookup(Index.kt:80)
          at app.nectarlink.android.ui.FilesKt${'$'}FilesPage${'$'}1.invoke(Files.kt:120)
          at app.nectarlink.android.ui.FilesKt.FilesPage(Files.kt:40)
          at app.nectarlink.android.ui.MainActivity.onResume(MainActivity.kt:12)
          at android.os.Handler.handleCallback(Handler.java:959)

        "Signal Catcher" daemon prio=10 tid=7 Runnable
          at app.nectarlink.android.Other.thread(Other.kt:1)
    """.trimIndent().lines()

    @Test
    fun theMainThreadSaysWhereItHung() {
        val read = AnrTrace.read(dump.asSequence())
        assertEquals("app.nectarlink.android.files.Index.lookup", read.frames.first())
        assertEquals("android.os.Handler.handleCallback", read.frames.last())
        assertFalse(read.frames.any { it.contains("Other") })
        assertEquals(
            "app.nectarlink.android.files.Index.lookup < app.nectarlink.android.ui.FilesKt\$FilesPage\$1.invoke" +
                " < app.nectarlink.android.ui.FilesKt.FilesPage",
            AnrTrace.location(read.frames),
        )
    }

    @Test
    fun aMainThreadOutsideOurCodeGivesItsTopFrame() {
        val idle = listOf(
            "\"main\" prio=5 tid=1 Native",
            "  at android.os.MessageQueue.nativePollOnce(Native method)",
            "  at android.os.MessageQueue.next(MessageQueue.java:335)",
            "",
        )
        assertEquals("android.os.MessageQueue.nativePollOnce", AnrTrace.location(AnrTrace.read(idle.asSequence()).frames))
        assertNull(AnrTrace.location(AnrTrace.read(sequenceOf("no threads here")).frames))
    }

    @Test
    fun whatTimedOutIsAFixedWordAndTheReasonStaysOut() {
        val subject = AnrTrace.read(dump.asSequence()).subject
        assertEquals("input", AnrTrace.kind(subject))
        assertEquals("not responding (input)", AnrTrace.message(AnrTrace.kind(subject)))
        assertEquals("broadcast", AnrTrace.kind("Broadcast of Intent { act=android.intent.action.SCREEN_OFF }"))
        assertEquals(
            "foreground service",
            AnrTrace.kind(
                "Context.startForegroundService() did not then call Service.startForeground(): " +
                    "ServiceRecord{1a2b u0 app.nectarlink.android/.webcam.WebcamService}",
            ),
        )
        assertEquals("service", AnrTrace.kind("executing service app.nectarlink.android/.service.LinkService"))
        assertEquals("job", AnrTrace.kind("No response to onStopJob"))
        assertEquals("other", AnrTrace.kind("Mum's phone"))
        assertEquals("input", AnrTrace.kind("user request after error: Input dispatching timed out"))
        assertNull(AnrTrace.kind(null))
        assertEquals("not responding", AnrTrace.message(null))
    }
}
