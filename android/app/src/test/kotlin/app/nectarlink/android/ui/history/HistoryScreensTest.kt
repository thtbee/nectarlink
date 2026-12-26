// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.history

import android.app.Application
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import app.nectarlink.core.ClipboardHistoryEntry
import app.nectarlink.core.ClipboardItemKind
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import app.nectarlink.core.TimelinePage
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** The Timeline and Clipboard history pages: what a tap does, what's in a row's menu, and Clear. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w400dp-h800dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class HistoryScreensTest {

    @get:Rule
    val compose = createComposeRule()

    private fun clip(id: String, text: String, kind: ClipboardItemKind = ClipboardItemKind.TEXT, mime: String? = null) = ClipboardHistoryEntry(
        id = id,
        kind = kind,
        text = text,
        mime = mime,
        deviceName = "Work PC",
        incoming = true,
        timestamp = 1_700_000_100L,
        pinned = false,
    )

    private fun entry(id: Long, kind: TimelineKind, title: String, detail: String = "", refId: String? = null) = TimelineEntry(
        id = id,
        kind = kind,
        deviceId = "pc-1",
        deviceName = "Studio PC",
        incoming = true,
        timestamp = 1_700_000_200L,
        title = title,
        detail = detail,
        target = "",
        sizeBytes = 0uL,
        durationSecs = 0uL,
        refId = refId,
        clipAvailable = refId != null,
        imageDataUrl = null,
    )

    private fun source(entries: List<TimelineEntry>, saved: MutableList<Triple<String, String?, Long?>> = mutableListOf(), cleared: () -> Unit = {}) =
        TimelineSource(
            revision = MutableStateFlow(0),
            page = { _, _, _, _ -> TimelinePage(items = entries, hasMore = false, total = entries.size.toUInt()) },
            saveClipImage = { id, mime, at ->
                saved += Triple(id, mime, at)
                true
            },
            clear = cleared,
        )

    @Test
    fun aTapCopiesAClipAndOnlyAPictureCanBeSaved() {
        val copied = mutableListOf<String>()
        val saved = mutableListOf<Triple<String, String?, Long?>>()
        compose.setContent {
            MaterialTheme {
                ClipboardHistoryScreen(
                    entries = listOf(clip("img", "", ClipboardItemKind.IMAGE, "image/png"), clip("txt", "Hello world")),
                    actions = ClipboardHistoryActions(
                        copy = { copied += it },
                        saveImage = { id, mime, at ->
                            saved += Triple(id, mime, at)
                            true
                        },
                    ),
                    onBack = {},
                )
            }
        }
        compose.onNodeWithText("Hello world").performClick()
        assertEquals(listOf("txt"), copied)

        compose.onNodeWithContentDescription("Options for Hello world").performClick()
        compose.onNodeWithText("Save").assertDoesNotExist()
        compose.onNodeWithText("Pin").performClick()

        compose.onNodeWithContentDescription("Options for Image").performClick()
        compose.onNodeWithText("Save").performClick()
        compose.waitForIdle()
        assertEquals(listOf(Triple("img", "image/png", 1_700_000_100L)), saved)
        compose.onNodeWithContentDescription("Options for Image").performClick()
        compose.onNodeWithText("Saved").assertIsDisplayed().assertIsNotEnabled()
    }

    @Test
    fun aSecretStaysHiddenUntilItsTapped() {
        val copied = mutableListOf<String>()
        compose.setContent {
            MaterialTheme {
                ClipboardHistoryScreen(
                    entries = listOf(clip("pw", "x7#Kq9!vTz2")),
                    actions = ClipboardHistoryActions(copy = { copied += it }),
                    onBack = {},
                )
            }
        }
        compose.onNodeWithText("x7#Kq9!vTz2").assertDoesNotExist()
        compose.onNodeWithText("Copied text").performClick()
        assertTrue(copied.isEmpty())
        compose.onNodeWithText("x7#Kq9!vTz2").performClick()
        assertEquals(listOf("pw"), copied)
    }

    @Test
    fun aTimelinePictureIsSavedFromItsMenu() {
        val saved = mutableListOf<Triple<String, String?, Long?>>()
        val picture = entry(1, TimelineKind.CLIP, "Image clip", "image/jpeg", refId = "clip-img-1")
        compose.setContent {
            MaterialTheme { TimelineScreen(devices = emptyList(), source = source(listOf(picture), saved), onOpenChat = {}, onBack = {}) }
        }
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Options for Image clip").performClick()
        compose.onNodeWithText("Save").performClick()
        compose.waitForIdle()
        assertEquals(listOf(Triple("clip-img-1", "image/jpeg", 1_700_000_200L)), saved)
    }

    @Test
    fun clearingAsksFirst() {
        var cleared = 0
        compose.setContent {
            MaterialTheme {
                TimelineScreen(
                    devices = emptyList(),
                    source = source(listOf(entry(1, TimelineKind.SESSION, "Mirroring"))) { cleared++ },
                    onOpenChat = {},
                    onBack = {},
                )
            }
        }
        compose.waitForIdle()
        compose.onNodeWithContentDescription("More options").performClick()
        compose.onNodeWithText("Clear all").performClick()
        assertEquals(0, cleared)
        compose.onNodeWithText("Clear the Timeline?").assertIsDisplayed()
        compose.onNodeWithText("Clear").performClick()
        assertEquals(1, cleared)
    }

    @Test
    fun withOnlyMessagesLeftTheresNothingToClear() {
        compose.setContent {
            MaterialTheme {
                TimelineScreen(
                    devices = emptyList(),
                    source = source(listOf(entry(1, TimelineKind.MESSAGE, "", "On my way", refId = "chat:1"))),
                    onOpenChat = {},
                    onBack = {},
                )
            }
        }
        compose.waitForIdle()
        compose.onNodeWithText("On my way").assertIsDisplayed()
        compose.onNodeWithContentDescription("More options").assertDoesNotExist()
    }
}
