// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import android.app.Application
import android.window.BackEvent
import android.window.OnBackAnimationCallback
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import androidx.navigationevent.NavigationEventDispatcher
import androidx.navigationevent.NavigationEventHandler
import androidx.navigationevent.NavigationEventInfo
import androidx.navigationevent.OnBackInvokedOverlayInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/**
 * A menu that closes during a back swipe, or while one that was let go settles (#1852). As its
 * window goes, Android cancels the swipe, then Compose's popup takes its input from its dispatcher,
 * and only in a later message Android resets the swipe's animation, which reports progress once
 * more. The androidx.navigationevent that Activity and Compose bring by themselves throws on that.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class BackSwipeOnClosedMenuTest {
    /** The menu's window, as Android has it. */
    private class Window : OnBackInvokedDispatcher {
        var callback: OnBackAnimationCallback? = null

        override fun registerOnBackInvokedCallback(priority: Int, callback: OnBackInvokedCallback) {
            this.callback = callback as OnBackAnimationCallback
        }

        override fun unregisterOnBackInvokedCallback(callback: OnBackInvokedCallback) {
            this.callback = null
        }

        /** What `ViewRootImpl.doDie` does before the views are told: every callback is let go. */
        fun close() {
            callback?.onBackCancelled()
            callback = null
        }
    }

    private val heard = mutableListOf<String>()
    private val window = Window()
    private val menu = NavigationEventDispatcher().apply {
        addHandler(
            object : NavigationEventHandler<NavigationEventInfo>(NavigationEventInfo.None, isBackEnabled = true) {
                override fun onBackCompleted() {
                    heard += "back"
                }
            },
        )
    }

    private fun event(progress: Float) = BackEvent(500f, 900f, progress, BackEvent.EDGE_LEFT)

    @Test
    fun progressAfterTheMenuClosedIsLeftOut() {
        val input = OnBackInvokedOverlayInput(window)
        menu.addInput(input)
        val swipe = window.callback!!
        swipe.onBackStarted(event(0f))
        swipe.onBackProgressed(event(0.2f))

        window.close()
        menu.removeInput(input)
        assertNull(window.callback)
        // `BackProgressAnimator.reset`: progress 0, then what was to follow the settling.
        swipe.onBackProgressed(event(0f))
        swipe.onBackCancelled()
        assertEquals(emptyList<String>(), heard)
    }

    @Test
    fun aMenuStillOpenClosesOnBack() {
        menu.addInput(OnBackInvokedOverlayInput(window))
        val swipe = window.callback!!
        swipe.onBackStarted(event(0f))
        swipe.onBackProgressed(event(0.9f))
        swipe.onBackInvoked()
        assertEquals(listOf("back"), heard)
    }
}
