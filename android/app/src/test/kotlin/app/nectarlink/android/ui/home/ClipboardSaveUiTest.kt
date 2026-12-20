// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import app.nectarlink.core.ClipboardHistoryEntry
import app.nectarlink.core.ClipboardItemKind
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class ClipboardSaveUiTest {

    @get:Rule
    val compose = createComposeRule()

    @Test
    fun `ClipboardHistoryDialog shows Save button only for image clips and marks Saved after saving`() {
        val savedCalls = mutableListOf<Triple<String, String?, Long?>>()
        val entries = listOf(
            ClipboardHistoryEntry(
                id = "img-1",
                kind = ClipboardItemKind.IMAGE,
                text = "",
                mime = "image/png",
                deviceName = "Work PC",
                incoming = true,
                timestamp = 1_700_000_100L,
                pinned = false,
            ),
            ClipboardHistoryEntry(
                id = "txt-1",
                kind = ClipboardItemKind.TEXT,
                text = "Hello world",
                mime = null,
                deviceName = "Work PC",
                incoming = true,
                timestamp = 1_700_000_050L,
                pinned = false,
            ),
        )

        compose.setContent {
            MaterialTheme {
                ClipboardHistoryDialog(
                    entries = entries,
                    onCopy = {},
                    onSaveImage = { id, mime, ts ->
                        savedCalls += Triple(id, mime, ts)
                        true
                    },
                    onPin = { _, _ -> },
                    onDelete = {},
                    onClearAll = {},
                    loadImage = { null },
                    onDismiss = {},
                )
            }
        }

        // Only the image clip gets a Save button (not the text clip).
        assertEquals(1, compose.onAllNodesWithText("Save").fetchSemanticsNodes().size)
        compose.onNodeWithText("Save").assertIsDisplayed().performClick()
        compose.waitForIdle()

        assertEquals(listOf(Triple("img-1", "image/png", 1_700_000_100L)), savedCalls)
        compose.onNodeWithText("Saved").assertIsDisplayed().assertIsNotEnabled()
    }

    @Test
    fun `TimelineDialog shows Save button for available image clips and saves on tap`() {
        val savedCalls = mutableListOf<Triple<String, String?, Long?>>()
        val timeline = listOf(
            TimelineEntry(
                id = 1L,
                kind = TimelineKind.CLIP,
                deviceId = "pc-1",
                deviceName = "Studio PC",
                incoming = true,
                timestamp = 1_700_000_200L,
                title = "Image clip",
                detail = "image/jpeg",
                target = "",
                sizeBytes = 4096uL,
                durationSecs = 0uL,
                refId = "clip-img-1",
                clipAvailable = true,
                imageDataUrl = "data:image/jpeg;base64,/9j/4AAQ",
            ),
            TimelineEntry(
                id = 2L,
                kind = TimelineKind.CLIP,
                deviceId = "pc-1",
                deviceName = "Studio PC",
                incoming = true,
                timestamp = 1_700_000_150L,
                title = "Plain snippet",
                detail = "text",
                target = "",
                sizeBytes = 0uL,
                durationSecs = 0uL,
                refId = "clip-txt-1",
                clipAvailable = true,
                imageDataUrl = null,
            ),
        )

        compose.setContent {
            MaterialTheme {
                TimelineDialog(
                    timeline = HomeTimelineSlice(entries = timeline),
                    devices = emptyList(),
                    queryPage = { _, _, _, _ -> null },
                    onCopyClip = {},
                    onSaveClipImage = { id, mime, ts ->
                        savedCalls += Triple(id, mime, ts)
                        true
                    },
                    onResend = {},
                    onDelete = {},
                    onClearAll = {},
                    loadClipImage = { null },
                    onOpenChat = {},
                    onDismiss = {},
                )
            }
        }

        assertEquals(1, compose.onAllNodesWithText("Save").fetchSemanticsNodes().size)
        compose.onNodeWithText("Save").assertIsDisplayed().performClick()
        compose.waitForIdle()

        assertEquals(listOf(Triple("clip-img-1", "image/jpeg", 1_700_000_200L)), savedCalls)
        compose.onNodeWithText("Saved").assertIsDisplayed().assertIsNotEnabled()
    }
}
