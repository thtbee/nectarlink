// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import android.accessibilityservice.AccessibilityServiceInfo.CAPABILITY_CAN_PERFORM_GESTURES
import android.accessibilityservice.AccessibilityServiceInfo.CAPABILITY_CAN_REQUEST_FILTER_KEY_EVENTS
import android.accessibilityservice.AccessibilityServiceInfo.CAPABILITY_CAN_REQUEST_TOUCH_EXPLORATION
import android.accessibilityservice.AccessibilityServiceInfo.CAPABILITY_CAN_RETRIEVE_WINDOW_CONTENT
import android.accessibilityservice.AccessibilityServiceInfo.FEEDBACK_ALL_MASK
import android.accessibilityservice.AccessibilityServiceInfo.FEEDBACK_AUDIBLE
import android.accessibilityservice.AccessibilityServiceInfo.FEEDBACK_BRAILLE
import android.accessibilityservice.AccessibilityServiceInfo.FEEDBACK_GENERIC
import android.accessibilityservice.AccessibilityServiceInfo.FEEDBACK_HAPTIC
import android.accessibilityservice.AccessibilityServiceInfo.FEEDBACK_SPOKEN
import android.accessibilityservice.AccessibilityServiceInfo.FEEDBACK_VISUAL
import android.accessibilityservice.AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS
import android.accessibilityservice.AccessibilityServiceInfo.FLAG_REQUEST_FILTER_KEY_EVENTS
import android.accessibilityservice.AccessibilityServiceInfo.FLAG_REQUEST_TOUCH_EXPLORATION_MODE
import android.accessibilityservice.AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which declared services Pause for banking apps may offer (#1187). */
class BankingServiceChoicesTest {
    private fun assistive(tool: Boolean = false, feedback: Int = FEEDBACK_GENERIC, capabilities: Int = 0, flags: Int = 0) =
        BankingServiceChoices.declaresAssistive(tool, feedback, capabilities, flags)

    @Test
    fun `dictation, motion sickness and call recording services are offered without declaring anything`() {
        // Most apps never say whether they're a tool, and use generic feedback.
        val dictation = assistive(capabilities = CAPABILITY_CAN_RETRIEVE_WINDOW_CONTENT or CAPABILITY_CAN_PERFORM_GESTURES)
        val motionSickness = assistive(feedback = FEEDBACK_VISUAL)
        val callRecorder = assistive(
            capabilities = CAPABILITY_CAN_RETRIEVE_WINDOW_CONTENT,
            flags = FLAG_RETRIEVE_INTERACTIVE_WINDOWS or FLAG_REPORT_VIEW_IDS,
        )
        assertFalse(dictation)
        assertFalse(motionSickness)
        assertFalse(callRecorder)
        assertFalse(assistive(feedback = 0))
        assertFalse(assistive(feedback = FEEDBACK_HAPTIC or FEEDBACK_VISUAL))
    }

    @Test
    fun `screen readers and other tools are never offered`() {
        // TalkBack: a declared tool with spoken feedback that explores by touch.
        assertTrue(
            assistive(
                tool = true,
                feedback = FEEDBACK_SPOKEN or FEEDBACK_HAPTIC or FEEDBACK_AUDIBLE,
                capabilities = CAPABILITY_CAN_REQUEST_TOUCH_EXPLORATION,
                flags = FLAG_REQUEST_TOUCH_EXPLORATION_MODE,
            ),
        )
        // A declared tool, whatever its feedback.
        assertTrue(assistive(tool = true, feedback = FEEDBACK_VISUAL))
    }

    @Test
    fun `spoken, audible or braille feedback alone keeps a service off the list`() {
        assertTrue(assistive(feedback = FEEDBACK_SPOKEN))
        assertTrue(assistive(feedback = FEEDBACK_AUDIBLE or FEEDBACK_VISUAL))
        assertTrue(assistive(feedback = FEEDBACK_BRAILLE))
        // Some apps declare every kind of feedback; that includes spoken.
        assertTrue(assistive(feedback = FEEDBACK_ALL_MASK))
    }

    @Test
    fun `touch exploration or key filtering keeps an undeclared service off the list`() {
        assertTrue(assistive(capabilities = CAPABILITY_CAN_REQUEST_TOUCH_EXPLORATION))
        assertTrue(assistive(flags = FLAG_REQUEST_TOUCH_EXPLORATION_MODE))
        // How switch access reads its switches.
        assertTrue(assistive(capabilities = CAPABILITY_CAN_REQUEST_FILTER_KEY_EVENTS))
        assertTrue(assistive(flags = FLAG_REQUEST_FILTER_KEY_EVENTS))
    }
}
