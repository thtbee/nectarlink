// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    fun aMainThreadOutsideOurCodeGivesItsTopFiveFrames() {
        val idle = """
            Subject: Input dispatching timed out (Application does not have a focused window)

            "main" prio=5 tid=1 Native
              at android.os.MessageQueue.nativePollOnce(Native method)
              at android.os.MessageQueue.next(MessageQueue.java:335)
              at android.os.Looper.loopOnce(Looper.java:187)
              at android.os.Looper.loop(Looper.java:294)
              at android.app.ActivityThread.main(ActivityThread.java:8177)
              at java.lang.reflect.Method.invoke(Native method)
              at com.android.internal.os.RuntimeInit${'$'}MethodAndArgsCaller.run(RuntimeInit.java:552)

        """.trimIndent().lines()
        val read = AnrTrace.read(idle.asSequence())
        assertEquals(
            "android.os.MessageQueue.nativePollOnce < android.os.MessageQueue.next" +
                " < android.os.Looper.loopOnce < android.os.Looper.loop < android.app.ActivityThread.main",
            AnrTrace.location(read.frames),
        )
        assertEquals("no focused window", AnrTrace.kind(read.subject))
        assertEquals("not responding (no focused window)", AnrTrace.message(AnrTrace.kind(read.subject)))
        assertNull(AnrTrace.location(AnrTrace.read(sequenceOf("no threads here")).frames))
    }

    @Test
    fun frameworkHangDeduplicatesAndStopsAtWholeFramesWithinLimit() {
        val frameworkHang = """
            Subject: Input dispatching timed out (Waiting because the touched window's input channel is full.)

            "main" prio=5 tid=1 Native
              at android.os.BinderProxy.transactNative(Native method)
              at android.os.BinderProxy.transact(BinderProxy.java:584)
              at android.os.BinderProxy.transact(BinderProxy.java:580)
              at android.view.IWindowSession${'$'}Stub${'$'}Proxy.relayout(IWindowSession.java:1600)
              at android.view.ViewRootImpl.relayoutWindow(ViewRootImpl.java:9912)
              at android.view.ViewRootImpl.performTraversals(ViewRootImpl.java:3900)
              at android.view.ViewRootImpl.doTraversal(ViewRootImpl.java:2500)

        """.trimIndent().lines()
        val read = AnrTrace.read(frameworkHang.asSequence())
        val location = AnrTrace.location(read.frames)!!
        // Four whole frames fit in 200 chars; the 5th would push past 200 and is left out.
        assertEquals(
            "android.os.BinderProxy.transactNative < android.os.BinderProxy.transact" +
                " < android.view.IWindowSession\$Stub\$Proxy.relayout < android.view.ViewRootImpl.relayoutWindow",
            location,
        )
        assertEquals("input: channel full", AnrTrace.kind(read.subject))
    }

    @Test
    fun whatTimedOutIsAFixedPhraseAndTheReasonStaysOut() {
        val subject = AnrTrace.read(dump.asSequence()).subject
        assertEquals("input: motion event", AnrTrace.kind(subject))
        assertEquals("not responding (input: motion event)", AnrTrace.message(AnrTrace.kind(subject)))
        assertEquals(
            "no focused window",
            AnrTrace.kind("Input dispatching timed out (Application does not have a focused window)"),
        )
        assertEquals(
            "no focused window",
            AnrTrace.kind(
                "Input dispatching timed out (Waiting because no window has focus but there is a focused " +
                    "application that may eventually add a window when it finishes starting up.)",
            ),
        )
        assertEquals(
            "input: key event",
            AnrTrace.kind("Input dispatching timed out (1a2b Mum's chat is not responding. Waited 5001ms for KeyEvent)"),
        )
        assertEquals(
            "input: focus event",
            AnrTrace.kind("Input dispatching timed out (1a2b Secret Note is not responding. Waited 5001ms for FocusEvent)"),
        )
        assertEquals(
            "input: window not responding",
            AnrTrace.kind("Input dispatching timed out (1a2b Alice's window is not responding.)"),
        )
        assertEquals(
            "input: waiting",
            AnrTrace.kind("Input dispatching timed out (Waiting because the touched window has not finished)"),
        )
        assertEquals(
            "input: window paused",
            AnrTrace.kind("Input dispatching timed out (Waiting because the focused window is paused)"),
        )
        assertEquals(
            "input: channel unregistered",
            AnrTrace.kind("Input dispatching timed out (Waiting because the input channel is not registered)"),
        )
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
        assertEquals("startup", AnrTrace.kind("Process ProcessRecord{1a2b app.nectarlink.android} failed to complete startup"))
        assertEquals("other", AnrTrace.kind("Mum's phone"))
        assertEquals("input", AnrTrace.kind("user request after error: Input dispatching timed out"))
        assertNull(AnrTrace.kind(null))
        assertEquals("not responding", AnrTrace.message(null))

        // Off the screen Android only says "bg anr"; the dump knows what timed out, from Android 12 on.
        assertEquals("in the background", AnrTrace.kind("bg anr", null))
        assertEquals("broadcast", AnrTrace.kind("bg anr", "Broadcast of Intent { act=android.intent.action.SCREEN_OFF }"))

        // Subject sub-reason beats a generic exit description.
        assertEquals(
            "no focused window",
            AnrTrace.kind(
                "Input dispatching timed out",
                "Input dispatching timed out (Application does not have a focused window)",
            ),
        )
        assertEquals(
            "input: motion event",
            AnrTrace.kind("anr", subject),
        )
        assertEquals(
            "no focused window",
            AnrTrace.kind("Input dispatching timed out (Application does not have a focused window)", null),
        )
    }
}
