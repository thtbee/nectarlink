// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AccessibilityPauseRestoreTest {
    private val reader = "example.reader/.ReaderService"
    private val captions = "example.captions/.CaptionService"
    private val automation = "example.automation/.AutomationService"
    private val automationLong = "example.automation/example.automation.AutomationService"
    private val layout = "example.layout/.LayoutService"

    @Test
    fun `the accessibility flag follows the last service out and back`() {
        val empty = AccessibilityServices.withoutExact(automation, setOf(automationLong))
        assertEquals(0, AccessibilityServices.enabledFlag(empty))
        val restored = AccessibilityServices.restorePaused("", automation, setOf(automationLong))
        assertEquals(1, AccessibilityServices.enabledFlag(restored))
        assertEquals(1, AccessibilityServices.enabledFlag(AccessibilityServices.withoutExact("$reader:$automation", setOf(automation))))
    }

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
    fun `pausing takes out only the chosen services and leaves the rest in order`() {
        val ours = "app.nectarlink/app.nectarlink.android.mirror.InputService"
        val other = "example.automation/.automationService"
        assertEquals(
            listOf(reader, ours, other, captions),
            AccessibilityServices.withoutExact("$reader:$automation:$ours:$other:$captions", setOf(automationLong)),
        )
    }

    @Test
    fun `pausing then restoring gives back the original list`() {
        val original = "$layout:$reader:$automation:$captions"
        val paused = setOf(layout, automationLong)
        val during = AccessibilityServices.join(AccessibilityServices.withoutExact(original, paused))
        assertEquals(listOf(reader, captions), AccessibilityServices.parse(during))
        assertEquals(AccessibilityServices.parse(original), AccessibilityServices.restorePaused(during, original, paused))
    }

    @Test
    fun `restoring into an empty list brings every paused service back in order`() {
        val original = "$automation:$layout"
        assertEquals(listOf(automation, layout), AccessibilityServices.restorePaused("", original, setOf(automation, layout)))
        assertEquals(listOf(automation, layout), AccessibilityServices.restorePaused(null, original, setOf(automation, layout)))
    }

    @Test
    fun `screen readers and switch access are never offered by name`() {
        listOf(
            "com.google.android.marvin.talkback/.TalkBackService",
            "Select to Speak",
            "com.samsung.accessibility/.universalswitch.UniversalSwitchService",
            "Switch Access",
            "BrailleBack",
            "Voice Access",
            "Screen Reader",
        ).forEach { assertTrue(it, BankingServiceChoices.looksAssistive(it)) }
        listOf("example.captions/.CaptionService", "Edge gestures", "Tasker").forEach {
            assertFalse(it, BankingServiceChoices.looksAssistive(it))
        }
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
