// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.banking

import org.junit.Assert.assertEquals
import org.junit.Test

class AccessibilityPauseRestoreTest {
    private val reader = "example.reader/.ReaderService"
    private val captions = "example.captions/.CaptionService"
    private val automation = "example.automation/.AutomationService"
    private val automationLong = "example.automation/example.automation.AutomationService"
    private val layout = "example.layout/.LayoutService"

    @Test
    fun `restores paused services in their original order and spelling`() {
        assertEquals(
            listOf(layout, reader, automation, captions),
            AccessibilityServices.restorePaused(
                "$reader:$captions",
                "$layout:$reader:$automation:$captions",
                setOf(automationLong, layout),
            ),
        )
    }

    @Test
    fun `recognizes a service already restored under an equivalent component name`() {
        assertEquals(
            listOf(reader, automationLong),
            AccessibilityServices.restorePaused("$reader:$automationLong", "$reader:$automation", setOf(automation)),
        )
    }

    @Test
    fun `distinguishes differently cased service classes`() {
        val other = "example.automation/.automationService"
        assertEquals(
            listOf(other, automation, reader),
            AccessibilityServices.restorePaused("$other:$reader", "$other:$automation:$reader", setOf(automationLong)),
        )
    }

    @Test
    fun `keeps a service enabled during the pause`() {
        assertEquals(
            listOf(reader, automation, captions, layout),
            AccessibilityServices.restorePaused(
                "$reader:$captions:$layout",
                "$reader:$automation:$captions",
                setOf(automation),
            ),
        )
    }

    @Test
    fun `does not reenable a service removed independently during the pause`() {
        assertEquals(
            listOf(automation, captions),
            AccessibilityServices.restorePaused(captions, "$reader:$automation:$captions", setOf(automation)),
        )
    }

    @Test
    fun `retrying restoration does not change the restored list`() {
        val original = "$automation:$reader"
        val paused = setOf(automation)
        val restored = AccessibilityServices.restorePaused(reader, original, paused)

        assertEquals(
            listOf(automation, reader),
            AccessibilityServices.restorePaused(restored.joinToString(":"), original, paused),
        )
    }
}
