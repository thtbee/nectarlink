// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.chat

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.IntSize
import app.nectarlink.android.core.QueueItemUi
import app.nectarlink.core.FfiNotSent
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.InputStream
import java.util.TimeZone

class ChatNotesTest {
    private fun entry(
        id: Long,
        timestamp: Long,
        refId: String? = "chat:n$id",
        kind: TimelineKind = TimelineKind.MESSAGE,
        device: String = "pc",
        incoming: Boolean = true,
        detail: String = "note $id",
    ) = TimelineEntry(
        id = id,
        kind = kind,
        deviceId = device,
        deviceName = "Desk",
        incoming = incoming,
        timestamp = timestamp,
        title = "",
        detail = detail,
        target = "",
        sizeBytes = 0uL,
        durationSecs = 0uL,
        refId = refId,
        clipAvailable = false,
        imageDataUrl = null,
    )

    private fun note(incoming: Boolean, timestamp: Long = 0L, id: String = "a", state: NoteState = NoteState.Sent) =
        ChatNote(entryId = 1, noteId = id, text = "hi", incoming = incoming, timestamp = timestamp, state = state)

    @Test
    fun `a note's id is what follows chat colon in its ref`() {
        assertEquals("abc123", chatNoteId("chat:abc123"))
        assertNull(chatNoteId("chat:"))
        assertNull(chatNoteId("clip-1"))
        assertNull(chatNoteId(null))
    }

    @Test
    fun `the chat shows only that device's notes, oldest first`() {
        val timeline = listOf(
            entry(5, timestamp = 300),
            entry(4, timestamp = 200, kind = TimelineKind.CLIP, refId = "clip"),
            entry(3, timestamp = 200, device = "tablet"),
            entry(2, timestamp = 100, incoming = false, detail = "mine"),
            entry(1, timestamp = 100),
        )
        val notes = chatNotes(timeline, "pc")
        assertEquals(listOf("n1", "n2", "n5"), notes.map { it.noteId })
        assertEquals("mine", notes[1].text)
        assertFalse(notes[1].incoming)
        assertTrue(notes[0].incoming)
    }

    @Test
    fun `an entry without a note id is left out, and a note shows once`() {
        val timeline = listOf(
            entry(1, timestamp = 10, refId = null),
            entry(2, timestamp = 20, refId = "chat:same"),
            entry(3, timestamp = 30, refId = "chat:same"),
        )
        assertEquals(listOf(2L), chatNotes(timeline, "pc").map { it.entryId })
    }

    @Test
    fun `a note says whether it still waits, by what the core keeps in its target`() {
        val timeline = listOf(
            entry(1, timestamp = 1, incoming = false),
            entry(2, timestamp = 2, incoming = false).copy(target = "waiting"),
            entry(3, timestamp = 3, incoming = false).copy(target = "sending"),
            entry(4, timestamp = 4, incoming = false).copy(target = "failed"),
        )
        assertEquals(
            listOf(NoteState.Sent, NoteState.Waiting, NoteState.Waiting, NoteState.Failed),
            chatNotes(timeline, "pc").map { it.state },
        )
    }

    @Test
    fun `only this phone's notes can be changed, while the change can reach the device or the note hasn't`() {
        val mine = listOf(NoteAction.Copy, NoteAction.Select, NoteAction.Edit, NoteAction.Delete)
        val fixed = listOf(NoteAction.Copy, NoteAction.Select, NoteAction.Delete)
        assertEquals(mine, noteActions(note(incoming = false), online = true, tooOld = false))
        assertEquals(fixed, noteActions(note(incoming = false), online = false, tooOld = false))
        assertEquals(fixed, noteActions(note(incoming = false), online = true, tooOld = true))
        assertEquals(fixed, noteActions(note(incoming = true), online = true, tooOld = false))
        val waits = note(incoming = false, state = NoteState.Waiting)
        assertEquals(mine, noteActions(waits, online = false, tooOld = false))
        val failed = note(incoming = false, state = NoteState.Failed)
        assertEquals(
            listOf(NoteAction.Copy, NoteAction.Select, NoteAction.Retry, NoteAction.Delete),
            noteActions(failed, online = false, tooOld = true),
        )
    }

    @Test
    fun `a new note can be written while the device is away, and a sent one not changed`() {
        assertNull(composerBlock(online = true, tooOld = false))
        assertNull(composerBlock(online = false, tooOld = false))
        assertEquals(ComposerBlock.TooOld, composerBlock(online = false, tooOld = true))
        assertEquals(ComposerBlock.TooOld, composerBlock(online = true, tooOld = true))
        assertEquals(ComposerBlock.Offline, composerBlock(online = false, tooOld = false, editing = note(incoming = false)))
        assertNull(composerBlock(online = true, tooOld = false, editing = note(incoming = false)))
        val waits = note(incoming = false, state = NoteState.Waiting)
        assertNull(composerBlock(online = false, tooOld = false, editing = waits))
    }

    @Test
    fun `a note is sent without blank lines around it, and must have text within the limit`() {
        assertEquals("  two\nlines", noteText("\n\n  two\nlines \n\n"))
        assertFalse(sendable(""))
        assertFalse(sendable(" \n\t"))
        assertTrue(sendable("hi"))
        assertTrue(sendable("x".repeat(CHAT_MAX_CHARS)))
        assertFalse(sendable("x".repeat(CHAT_MAX_CHARS + 1)))
        assertEquals(1, charsOver("x".repeat(CHAT_MAX_CHARS + 1)))
        // Counted in characters, as the core counts them, not UTF-16 units.
        val emoji = "😀"
        assertTrue(sendable(emoji.repeat(CHAT_MAX_CHARS)))
        assertEquals(0, charsOver(emoji.repeat(CHAT_MAX_CHARS)))
    }

    @Test
    fun `a day label goes above the first note of each day`() {
        val utc = TimeZone.getTimeZone("UTC")
        val day = 86_400L
        val notes = listOf(
            note(incoming = true, timestamp = 10 * day + 100, id = "a"),
            note(incoming = false, timestamp = 10 * day + 5_000, id = "b"),
            note(incoming = true, timestamp = 11 * day + 1, id = "c"),
        )
        assertTrue(startsDay(notes, 0, utc))
        assertFalse(startsDay(notes, 1, utc))
        assertTrue(startsDay(notes, 2, utc))
    }

    private fun file(
        id: Long,
        timestamp: Long,
        kind: TimelineKind = TimelineKind.FILE,
        device: String = "pc",
        incoming: Boolean = true,
        title: String = "file$id.pdf",
        target: String = "/storage/emulated/0/Download/file$id.pdf",
    ) = entry(id, timestamp, refId = "t$id", kind = kind, device = device, incoming = incoming, detail = "")
        .copy(title = title, target = target, sizeBytes = 1_000uL * id.toULong())

    @Test
    fun `files photos and recordings sit among the notes in time order, on the sender's side`() {
        val timeline = listOf(
            file(6, timestamp = 250, kind = TimelineKind.RECORDING, incoming = false, title = "Rec.m4a"),
            entry(5, timestamp = 300),
            file(4, timestamp = 150, kind = TimelineKind.PHOTO, title = "IMG_1.jpg"),
            entry(3, timestamp = 200, kind = TimelineKind.CLIP, refId = "clip"),
            entry(2, timestamp = 100, incoming = false),
            file(1, timestamp = 100, device = "tablet"),
            file(7, timestamp = 50, kind = TimelineKind.LINK),
            file(8, timestamp = 50, kind = TimelineKind.SESSION),
        )
        val items = chatItems(timeline, "pc")
        assertEquals(listOf(2L, 4L, 6L, 5L), items.map { it.entryId })
        val photo = items[1] as ChatAttachment
        assertEquals(TimelineKind.PHOTO, photo.kind)
        assertEquals("IMG_1.jpg", photo.name)
        assertEquals(4_000L, photo.sizeBytes)
        assertTrue(photo.incoming)
        val recording = items[2] as ChatAttachment
        assertFalse(recording.incoming)
        assertTrue(items[0] is ChatNote)
        assertTrue(items[3] is ChatNote)
    }

    @Test
    fun `a photo a PC fetched isn't in the chat, one taken here for it is`() {
        val fetched = file(1, timestamp = 100, kind = TimelineKind.PHOTO, incoming = false, title = "IMG_1.jpg")
        val taken = file(2, timestamp = 200, kind = TimelineKind.PHOTO, incoming = false, title = "Photo.jpg", target = "").copy(refId = null)
        val sent = file(3, timestamp = 300, incoming = false, title = "IMG_1.jpg")
        assertEquals(listOf(2L, 3L), chatItems(listOf(sent, taken, fetched), "pc").map { it.entryId })
    }

    @Test
    fun `photos a PC fetched don't hide the older ones behind them`() {
        fun photo(id: Long, fetched: Boolean) =
            file(id, timestamp = id, kind = TimelineKind.PHOTO, incoming = false).let { if (fetched) it else it.copy(refId = null) }
        // Newest first: 120 fetched, then three that were taken here.
        val all = (123L downTo 1L).map { photo(it, fetched = it > 3) }
        val offsets = mutableListOf<Int>()
        fun read(limit: Int) = newestInChat(limit) { offset ->
            offsets += offset
            all.drop(offset).take(50) to (offset + 50 < all.size)
        }
        assertEquals(listOf(3L, 2L) to true, read(2)?.let { (entries, more) -> entries.map { it.id } to more })
        assertEquals(listOf(0, 50, 100), offsets)
        assertEquals(listOf(3L, 2L, 1L) to false, read(10)?.let { (entries, more) -> entries.map { it.id } to more })
        assertNull(newestInChat(10) { null })
        assertEquals(emptyList<Long>() to false, newestInChat(10) { emptyList<TimelineEntry>() to false }?.let { (entries, more) -> entries.map { it.id } to more })
    }

    @Test
    fun `at the same second the older entry comes first, and each entry shows once`() {
        val timeline = listOf(
            file(3, timestamp = 100),
            entry(2, timestamp = 100),
            file(3, timestamp = 100),
            entry(1, timestamp = 100, refId = "chat:n2"),
        )
        val items = chatItems(timeline, "pc")
        assertEquals(listOf(2L, 3L), items.map { it.entryId })
        assertEquals(listOf("note_n2", "file_3"), items.map { it.key })
    }

    @Test
    fun `the newest entries of several reads, and whether there are more`() {
        val notes = listOf(entry(5, timestamp = 500), entry(2, timestamp = 200), entry(1, timestamp = 100))
        val files = listOf(file(4, timestamp = 400), file(3, timestamp = 300))
        val (top, more) = newestOf(listOf(notes to false, files to false), limit = 3)
        assertEquals(listOf(5L, 4L, 3L), top.map { it.id })
        assertTrue(more)

        val (all, noMore) = newestOf(listOf(notes to false, files to false, emptyList<TimelineEntry>() to false), limit = 10)
        assertEquals(listOf(5L, 4L, 3L, 2L, 1L), all.map { it.id })
        assertFalse(noMore)

        // A read that has more means there's more, even when everything fits.
        assertTrue(newestOf(listOf(notes to true), limit = 10).second)
        // The same entry read twice counts once.
        val (once, onceMore) = newestOf(listOf(notes to false, notes to false), limit = 3)
        assertEquals(listOf(5L, 2L, 1L), once.map { it.id })
        assertFalse(onceMore)
    }

    @Test
    fun `an attachment opens and shares only while its file is here, and can always be removed`() {
        assertEquals(
            listOf(AttachmentAction.Open, AttachmentAction.Share, AttachmentAction.Remove),
            attachmentActions(onPhone = true),
        )
        assertEquals(listOf(AttachmentAction.Remove), attachmentActions(onPhone = false))
        // Nothing to take off the timeline yet.
        assertEquals(listOf(AttachmentAction.Cancel), attachmentActions(onPhone = false, queued = true))
    }

    private fun queueItem(
        id: String,
        at: Long,
        peer: String = "pc",
        kind: FfiQueueKind = FfiQueueKind.FILES,
        status: FfiQueueStatus = FfiQueueStatus.Waiting,
        names: List<String> = emptyList(),
        done: Long = 0,
    ) = QueueItemUi(
        id = id,
        peerId = peer,
        peerName = "Desk",
        kind = kind,
        title = "$id.pdf",
        detail = "",
        totalBytes = 1_000,
        bytesDone = done,
        filesTotal = maxOf(1, names.size),
        createdAtMs = at * 1_000 + 300,
        expiresAtMs = 0,
        attempts = 0,
        status = status,
        why = (status as? FfiQueueStatus.Failed)?.why,
        firstTargets = listOf("/p/$id.pdf"),
        fileNames = names,
    )

    @Test
    fun `files that wait stand where they were added and keep their place and key once sent`() {
        val notes = listOf(entry(2, timestamp = 300, incoming = false), entry(1, timestamp = 100))
        val queue = listOf(
            queueItem("t1", at = 200),
            queueItem("t2", at = 200, names = listOf("a.jpg", "b.jpg")),
            queueItem("clip", at = 200, kind = FfiQueueKind.CLIPBOARD),
            queueItem("other", at = 200, peer = "tablet"),
        )
        val before = chatItems(notes, "pc", queuedSends(queue, "pc", emptySet()))
        assertEquals(listOf("note_n1", "send_t1", "send_t2", "note_n2"), before.map { it.key })
        assertEquals(listOf("a.jpg", "b.jpg"), (before[2] as ChatAttachment).queued?.files)

        // The first went: the timeline has it, and the queue still does for a moment.
        val sent = file(3, timestamp = 200, incoming = false).copy(refId = "t1")
        for (left in listOf(queue, queue.drop(1))) {
            val after = chatItems(notes + sent, "pc", queuedSends(left, "pc", emptySet()))
            assertEquals(before.map { it.key }, after.map { it.key })
            assertNull("once, as sent", (after[1] as ChatAttachment).queued)
        }
    }

    @Test
    fun `a queued send says how far it is, whether it's paused and why it failed`() {
        val queue = listOf(
            queueItem("going", at = 1, status = FfiQueueStatus.Sending, done = 250),
            queueItem("paused", at = 2, status = FfiQueueStatus.Sending, done = 500),
            queueItem("failed", at = 3, status = FfiQueueStatus.Failed(FfiNotSent.Unreachable)),
            queueItem("waits", at = 4),
        )
        val sends = queuedSends(queue, "pc", setOf("paused")).map { it.queued!! }
        assertEquals(
            listOf(SendState.Sending, SendState.Paused, SendState.Failed, SendState.Waiting),
            sends.map { it.state },
        )
        assertEquals(listOf(0.25f, 0.5f, null, null), sends.map { it.progress })
        assertEquals(FfiNotSent.Unreachable, sends[2].reason)
    }

    @Test
    fun `progress moves on without reading the chat again, and a send that left stays until it's read`() {
        val at = { done: Long -> queuedSends(listOf(queueItem("t", at = 1, status = FfiQueueStatus.Sending, done = done)), "pc", emptySet()) }
        val items = chatItems(listOf(entry(1, timestamp = 1)), "pc", at(100))
        val later = withProgress(items, at(900))
        assertEquals(0.9f, (later[1] as ChatAttachment).queued?.progress)
        assertEquals(items, withProgress(items, emptyList()))
    }

    @Test
    fun `an attachment about several files has no single target`() {
        val one = chatItems(listOf(file(1, timestamp = 1, target = "/a/b.jpg")), "pc").single() as ChatAttachment
        assertEquals("/a/b.jpg", one.singleTarget)
        val many = chatItems(listOf(file(2, timestamp = 1, target = "/a/b.jpg\n/a/c.jpg")), "pc").single() as ChatAttachment
        assertNull(many.singleTarget)
        val none = chatItems(listOf(file(3, timestamp = 1, target = "")), "pc").single() as ChatAttachment
        assertNull(none.singleTarget)
    }

    @Test
    fun `an attachment looks like what its file is`() {
        fun look(kind: TimelineKind, title: String, target: String = "") =
            attachmentLook(chatItems(listOf(file(1, timestamp = 1, kind = kind, title = title, target = target)), "pc").single() as ChatAttachment)
        assertEquals(AttachmentLook.Image, look(TimelineKind.FILE, "Cat.JPG"))
        assertEquals(AttachmentLook.Video, look(TimelineKind.FILE, "clip.mp4"))
        assertEquals(AttachmentLook.Audio, look(TimelineKind.FILE, "song.mp3"))
        assertEquals(AttachmentLook.File, look(TimelineKind.FILE, "report.pdf"))
        assertEquals(AttachmentLook.Image, look(TimelineKind.PHOTO, "Photo"))
        assertEquals(AttachmentLook.Audio, look(TimelineKind.RECORDING, "Recording"))
        // The file on this phone tells more than the title.
        assertEquals(AttachmentLook.Image, look(TimelineKind.FILE, "a.jpg and 2 more", target = "/x/a.png"))
        assertEquals(AttachmentLook.Image, look(TimelineKind.FILE, "a.png", target = "content://media/external/images/media/12"))
    }

    @Test
    fun `a picture opens in the viewer, a video plays here, and other files show their menu`() {
        assertEquals(AttachmentTap.View, attachmentTap(AttachmentLook.Image, onPhone = true))
        assertEquals(AttachmentTap.Play, attachmentTap(AttachmentLook.Video, onPhone = true))
        assertEquals(AttachmentTap.Menu, attachmentTap(AttachmentLook.File, onPhone = true))
        assertEquals(AttachmentTap.Menu, attachmentTap(AttachmentLook.Audio, onPhone = true))
        // Not on this phone: only Remove is left, in the menu.
        assertEquals(AttachmentTap.Menu, attachmentTap(AttachmentLook.Image, onPhone = false))
        assertEquals(AttachmentTap.Menu, attachmentTap(AttachmentLook.Video, onPhone = false))
    }

    @Test
    fun `a large preview keeps the picture's shape, within limits`() {
        assertEquals(1.5f, previewRatio(1500, 1000), 0.001f)
        assertEquals(0.75f, previewRatio(1000, 4000), 0.001f)
        assertEquals(1.8f, previewRatio(4000, 500), 0.001f)
        assertEquals(4f / 3f, previewRatio(0, 0), 0.001f)
    }

    @Test
    fun `the viewer goes through the chat's pictures that are on this phone, oldest first`() {
        val items = chatItems(
            listOf(
                file(5, timestamp = 500, title = "late.png", target = "/p/late.png"),
                file(4, timestamp = 400, title = "gone.jpg", target = "/p/gone.jpg"),
                file(3, timestamp = 300, title = "clip.mp4", target = "/p/clip.mp4"),
                file(2, timestamp = 200, title = "a.jpg and 1 more", target = "/p/a.jpg\n/p/b.jpg"),
                entry(6, timestamp = 150),
                file(1, timestamp = 100, kind = TimelineKind.PHOTO, title = "IMG_1.jpg", target = "/p/IMG_1.jpg"),
            ),
            "pc",
        )
        val pictures = chatPictures(items) { it != "/p/gone.jpg" }
        assertEquals(listOf(1L, 5L), pictures.map { it.entryId })
    }

    @Test
    fun `a day label goes above the first item of each day, notes and files alike`() {
        val utc = TimeZone.getTimeZone("UTC")
        val day = 86_400L
        val items = chatItems(
            listOf(
                entry(1, timestamp = 10 * day + 100),
                file(2, timestamp = 11 * day + 5),
                entry(3, timestamp = 11 * day + 50),
            ),
            "pc",
        )
        assertTrue(startsDay(items, 0, utc))
        assertTrue(startsDay(items, 1, utc))
        assertFalse(startsDay(items, 2, utc))
    }

    @Test
    fun `sampled decode reads bounds then decodes from a second stream and closes both`() {
        var opened = 0
        var closed = 0
        fun trackingStream(): InputStream = object : ByteArrayInputStream(byteArrayOf(1, 2, 3)) {
            override fun close() {
                closed++
                super.close()
            }
        }

        var decodedSample = -1
        val result = decodeSampledWith(
            open = {
                opened++
                trackingStream()
            },
            readBounds = { 2560 to 1440 },
            decode = { _, sample ->
                decodedSample = sample
                "decoded-$sample"
            },
            maxSide = 640,
        )

        assertEquals("decoded-4", result)
        assertEquals(4, decodedSample)
        assertEquals(2, opened)
        assertEquals(2, closed)
    }

    @Test
    fun `sampled decode stops on missing streams or invalid image bounds`() {
        var decodeCalls = 0
        assertNull(
            decodeSampledWith(
                open = { null },
                readBounds = { 1280 to 720 },
                decode = { _, _ ->
                    decodeCalls++
                    "unexpected"
                },
            ),
        )
        assertEquals(0, decodeCalls)

        var invalidOpens = 0
        var invalidCloses = 0
        assertNull(
            decodeSampledWith(
                open = {
                    invalidOpens++
                    object : ByteArrayInputStream(byteArrayOf()) {
                        override fun close() {
                            invalidCloses++
                            super.close()
                        }
                    }
                },
                readBounds = { -1 to -1 },
                decode = { _, _ ->
                    decodeCalls++
                    "unexpected"
                },
            ),
        )
        assertEquals(1, invalidOpens)
        assertEquals(1, invalidCloses)
        assertEquals(0, decodeCalls)

        var secondMissingOpens = 0
        assertNull(
            decodeSampledWith(
                open = {
                    secondMissingOpens++
                    if (secondMissingOpens == 1) ByteArrayInputStream(byteArrayOf(1)) else null
                },
                readBounds = { 600 to 400 },
                decode = { _, _ ->
                    decodeCalls++
                    "unexpected"
                },
            ),
        )
        assertEquals(2, secondMissingOpens)
        assertEquals(0, decodeCalls)
    }

    @Test
    fun `files are attached by what the other device takes`() {
        val has = { ids: Set<String> -> { id: String -> id in ids } }
        assertTrue(canAttach(online = true, toAndroid = false, has(setOf("files.send"))))
        // A PC never has a phone's feature, so it mustn't be asked for it.
        assertFalse(canAttach(online = true, toAndroid = false, has(setOf("pair.files"))))
        assertTrue(canAttach(online = true, toAndroid = true, has(setOf("pair.files"))))
        // Offline they wait.
        assertTrue(canAttach(online = false, toAndroid = false, has(emptySet())))
    }

    @Test
    fun `half an emoji doesn't go into a note`() {
        assertEquals("cut \uFFFD", noteText("cut \uD83D"))
        assertEquals("", draftAfterSend("cut \uD83D", noteText("cut \uD83D")))
    }

    @Test
    fun `what was typed while a message was on its way stays`() {
        assertEquals("", draftAfterSend("hello ", "hello"))
        assertEquals("hello, and", draftAfterSend("hello, and", "hello"))
    }

    @Test
    fun `a new note being written comes back after an edit`() {
        val edit = ChatDraft("a long new note").edit("a", "old")
        assertEquals(ChatDraft("old", "a", "a long new note"), edit)
        assertEquals("given up", ChatDraft("a long new note"), edit.copy(text = "older").stopEditing())
        assertEquals("saved", ChatDraft("a long new note"), edit.copy(text = "older").arrived("a", "older"))
        assertEquals("another edit first", ChatDraft("a long new note"), edit.edit("b", "other").stopEditing())
        assertEquals("nothing to give up", ChatDraft("new"), ChatDraft("new").stopEditing())
    }

    @Test
    fun `what was typed while an edit or a note was on its way stays`() {
        assertEquals(ChatDraft("new\nolder, and"), ChatDraft("new").edit("a", "old").copy(text = "older, and").arrived("a", "older"))
        assertEquals("sent", ChatDraft(), ChatDraft("new").arrived(null, "new"))
        // The note went out while an older one was opened to change it.
        assertEquals(ChatDraft("old", "a"), ChatDraft("new").edit("a", "old").arrived(null, "new"))
        // The edit was given up before its answer came.
        assertEquals(ChatDraft("new"), ChatDraft("new").arrived("a", "old"))
    }

    @Test
    fun `the list follows a new message only from the end`() {
        val old = note(incoming = true, timestamp = 1, id = "a")
        val new = note(incoming = true, timestamp = 2, id = "b")
        assertEquals(ChatArrival.FOLLOW, chatArrival(null, old, listOf(old), atEnd = true))
        assertEquals(ChatArrival.FOLLOW, chatArrival(old, new, listOf(old, new), atEnd = true))
        assertEquals(ChatArrival.TELL, chatArrival(old, new, listOf(old, new), atEnd = false))
        // One's own message always comes into view.
        val mine = note(incoming = false, timestamp = 2, id = "c")
        assertEquals(ChatArrival.FOLLOW, chatArrival(old, mine, listOf(old, mine), atEnd = false))
        // The newest was deleted: that's no new message.
        assertEquals(ChatArrival.STAY, chatArrival(new, old, listOf(old), atEnd = false))
    }

    @Test
    fun `a zoomed picture can't be dragged off the screen`() {
        // A wide picture in an upright screen: 1000x500 shown as 1000x500 in 1000x2000.
        val box = IntSize(1000, 2000)
        assertEquals(Offset(0f, 0f), panLimit(IntSize(2000, 1000), box, 1f))
        assertEquals(Offset(500f, 0f), panLimit(IntSize(2000, 1000), box, 2f))
        assertEquals(Offset(2000f, 250f), panLimit(IntSize(2000, 1000), box, 5f))
        assertEquals(Offset.Zero, panLimit(IntSize(0, 0), box, 2f))
    }
}
