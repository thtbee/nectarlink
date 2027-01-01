// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.chat

import app.nectarlink.android.core.QueueItemUi
import app.nectarlink.android.core.isFileBacked
import app.nectarlink.android.core.whole
import app.nectarlink.core.FfiNotSent
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import java.util.Calendar
import java.util.TimeZone

/**
 * What the chat with one paired device shows (#698): notes typed on one
 * device, and the files, photos and recordings sent between the two.
 */
@androidx.compose.runtime.Immutable
sealed interface ChatItem {
    /** The timeline entry's ID. */
    val entryId: Long

    /** Came from the other device. */
    val incoming: Boolean

    /** Unix seconds. */
    val timestamp: Long

    /** The list key: stays the same while the item is on screen. */
    val key: String
}

/** How far a note got. */
enum class NoteState {
    /** The other device has it, or wrote it. */
    Sent,

    /** It goes out once the other device is connected. */
    Waiting,

    /** The other device doesn't take it: its app is too old, or it was unpaired. */
    Failed,
}

/** The state the core keeps in a note's `target`. */
fun noteState(target: String): NoteState = when (target) {
    "waiting", "sending" -> NoteState.Waiting
    "failed" -> NoteState.Failed
    else -> NoteState.Sent
}

/**
 * A note: notes typed on one device show on the other. Each note is a
 * timeline entry of kind MESSAGE, its text in `detail` and `chat:<id>` in
 * `refId`.
 */
@androidx.compose.runtime.Immutable
data class ChatNote(
    override val entryId: Long,
    /** The ID both devices know the note by. */
    val noteId: String,
    val text: String,
    /** Written on the other device. */
    override val incoming: Boolean,
    override val timestamp: Long,
    val state: NoteState = NoteState.Sent,
) : ChatItem {
    override val key: String get() = "note_$noteId"
}

/** How files still in the send queue stand. */
enum class SendState { Waiting, Sending, Paused, Failed }

/** What the chat shows of files that still have to go, besides the files. */
@androidx.compose.runtime.Immutable
data class QueuedSend(
    /** The queue item's ID. */
    val id: String,
    val state: SendState,
    /** How much went, 0 to 1, while it's sending or paused. */
    val progress: Float? = null,
    /** Why it failed, as the core says it. */
    val reason: FfiNotSent? = null,
    /** The names of the files that can be cancelled one by one. */
    val files: List<String> = emptyList(),
    val fileCount: Int = 1,
)

/**
 * A file, photo or recording sent between the two devices: a timeline entry
 * of kind FILE, PHOTO or RECORDING. Only this phone's timeline has it; it
 * isn't shared like a note. One that still has to go comes from the send
 * queue instead ([queued]).
 */
@androidx.compose.runtime.Immutable
data class ChatAttachment(
    override val entryId: Long,
    val kind: TimelineKind,
    /** The file's name, or "a.jpg and 2 more" for several. */
    val name: String,
    /** Where it is on this phone: a path or a `content://` URI, one per line. */
    val target: String,
    val sizeBytes: Long,
    override val incoming: Boolean,
    override val timestamp: Long,
    /** The transfer it went with, which the send queue knew it by too. */
    val transferId: String? = null,
    /** Set while it's in the send queue. */
    val queued: QueuedSend? = null,
) : ChatItem {
    // The same in the queue and once sent, so it stays one item of the list.
    override val key: String
        get() = if (transferId != null && !incoming) "send_$transferId" else "file_$entryId"

    /** The one file it's about on this phone, or null for several or none. */
    val singleTarget: String?
        get() = target.trim().takeIf { it.isNotEmpty() && "\n" !in it }
}

/** The timeline kinds the chat shows. */
val CHAT_KINDS: List<TimelineKind> = listOf(
    TimelineKind.MESSAGE,
    TimelineKind.FILE,
    TimelineKind.PHOTO,
    TimelineKind.RECORDING,
)

/** The timeline kinds the chat shows as attachments. */
private val ATTACHMENT_KINDS = setOf(TimelineKind.FILE, TimelineKind.PHOTO, TimelineKind.RECORDING)

/**
 * Whether [entry] belongs in the chat. A photo that a PC fetched, to show it in its Photos page or
 * to save it, is only on the timeline: nobody here sent it. It went as a transfer, unlike a
 * picture taken on this phone for the PC.
 */
fun isInChat(entry: TimelineEntry): Boolean =
    entry.kind != TimelineKind.PHOTO || entry.incoming || entry.refId == null

/**
 * The newest [limit] entries the chat shows of one timeline read, newest first, and whether there
 * are more. [page] reads on from the entry with that number; null when it can't be read. What the
 * chat leaves out doesn't count, or many photos in a row would look like the chat's end.
 */
fun newestInChat(limit: Int, page: (offset: Int) -> Pair<List<TimelineEntry>, Boolean>?): Pair<List<TimelineEntry>, Boolean>? {
    val shown = ArrayList<TimelineEntry>()
    var read = 0
    var hasMore = true
    while (hasMore && shown.size < limit) {
        val (entries, more) = page(read) ?: return null
        entries.filterTo(shown, ::isInChat)
        read += entries.size
        hasMore = more && entries.isNotEmpty()
    }
    return shown.take(limit) to (hasMore || shown.size > limit)
}

/** What a tap on an attachment offers. */
enum class AttachmentAction { Open, Share, Remove, Cancel }

/** What an attachment shows: a thumbnail for images and videos, else an icon. */
enum class AttachmentLook { Image, Video, Audio, File }

/** What a tap on a note offers. */
enum class NoteAction { Copy, Select, Retry, Edit, Delete }

/** Why the composer can't send now. */
enum class ComposerBlock {
    /** The device isn't connected, and it has the note being changed. */
    Offline,

    /** The device's app doesn't take notes yet. */
    TooOld,
}

/** The longest note, in characters (the protocol's `chat::TEXT_CHARS`). */
const val CHAT_MAX_CHARS = 8192

private const val REF_PREFIX = "chat:"

/** The note ID in a timeline entry's `refId`, or null when it isn't a note's. */
fun chatNoteId(refId: String?): String? =
    refId?.takeIf { it.startsWith(REF_PREFIX) }?.removePrefix(REF_PREFIX)?.takeIf { it.isNotEmpty() }

/**
 * The notes of the chat with [deviceId] among [entries] (the timeline, in any
 * order), oldest first: the order the chat shows them in, top to bottom.
 */
fun chatNotes(entries: List<TimelineEntry>, deviceId: String): List<ChatNote> =
    entries.asSequence()
        .filter { it.kind == TimelineKind.MESSAGE && it.deviceId == deviceId }
        .mapNotNull { entry ->
            val noteId = chatNoteId(entry.refId) ?: return@mapNotNull null
            ChatNote(
                entryId = entry.id,
                noteId = noteId,
                text = entry.detail,
                incoming = entry.incoming,
                timestamp = entry.timestamp,
                state = noteState(entry.target),
            )
        }
        .distinctBy { it.noteId }
        .sortedWith(compareBy<ChatNote>({ it.timestamp }, { it.entryId }))
        .toList()

/**
 * The files, photos and recordings in [queue] still to go to [deviceId], in the order they were
 * added. [paused] are the transfers someone paused.
 */
fun queuedSends(queue: List<QueueItemUi>, deviceId: String, paused: Set<String>): List<ChatAttachment> =
    queue.filter { it.peerId == deviceId && it.kind.isFileBacked() }.mapIndexed { index, item ->
        val state = when (item.status) {
            is FfiQueueStatus.Failed, is FfiQueueStatus.Expired -> SendState.Failed
            else -> when {
                item.id in paused -> SendState.Paused
                item.status is FfiQueueStatus.Sending -> SendState.Sending
                else -> SendState.Waiting
            }
        }
        val goes = state == SendState.Sending || state == SendState.Paused
        ChatAttachment(
            // No entry yet, and none has a negative one.
            entryId = -(index + 1L),
            kind = if (item.kind == FfiQueueKind.RECORDING) TimelineKind.RECORDING else TimelineKind.FILE,
            name = item.title,
            // A folder shows as one, once it's sent.
            target = if (item.kind == FfiQueueKind.FOLDER) "" else item.firstTargets.joinToString("\n"),
            sizeBytes = item.totalBytes,
            incoming = false,
            timestamp = item.createdAtMs / 1000,
            transferId = item.id,
            queued = QueuedSend(
                id = item.id,
                state = state,
                progress = if (goes && item.totalBytes > 0) {
                    (item.bytesDone.toFloat() / item.totalBytes).coerceIn(0f, 1f)
                } else {
                    null
                },
                reason = item.why,
                files = item.fileNames,
                fileCount = item.filesTotal,
            ),
        )
    }

/**
 * The chat with [deviceId] among [entries] (the timeline, in any order) and [sends] (what's still
 * in the send queue), oldest first: notes and attachments in the order the chat shows them, top
 * to bottom. Each entry shows once, and each note once; a send the timeline has already went a
 * moment ago, and shows as sent.
 */
fun chatItems(
    entries: List<TimelineEntry>,
    deviceId: String,
    sends: List<ChatAttachment> = emptyList(),
): List<ChatItem> {
    val seen = HashSet<Long>()
    val notes = chatNotes(entries, deviceId)
    notes.forEach { seen += it.entryId }
    val attachments = entries.asSequence()
        .filter { it.kind in ATTACHMENT_KINDS && it.deviceId == deviceId && isInChat(it) }
        .filter { seen.add(it.id) }
        .map { entry ->
            ChatAttachment(
                entryId = entry.id,
                kind = entry.kind,
                name = entry.title,
                target = entry.target,
                sizeBytes = entry.sizeBytes.toLong(),
                incoming = entry.incoming,
                timestamp = entry.timestamp,
                transferId = entry.refId,
            )
        }
        .toList()
    val sent = attachments.filterNot { it.incoming }.mapNotNullTo(HashSet()) { it.transferId }
    val waiting = sends.filter { it.transferId !in sent }
    // What's queued in the same second comes after what's there, in the queue's order: that's
    // where its entry will be.
    return (notes + attachments).sortedWith(compareBy<ChatItem>({ it.timestamp }, { it.entryId }))
        .plus(waiting)
        .sortedBy { it.timestamp }
}

/** [items] with the sends among them as they stand in [sends] now, however far they got since. */
fun withProgress(items: List<ChatItem>, sends: List<ChatAttachment>): List<ChatItem> {
    if (sends.isEmpty()) return items
    val now = sends.associateBy { it.transferId }
    return items.map { item ->
        if (item is ChatAttachment && item.queued != null) {
            now[item.transferId]?.let { item.copy(queued = it.queued) } ?: item
        } else {
            item
        }
    }
}

/**
 * The newest [limit] entries of several timeline reads (each newest first,
 * with whether it has more), newest first, and whether there are more. Each
 * read must hold its kind's newest [limit] entries, or all of them.
 */
fun newestOf(reads: List<Pair<List<TimelineEntry>, Boolean>>, limit: Int): Pair<List<TimelineEntry>, Boolean> {
    val all = reads.asSequence()
        .flatMap { it.first.asSequence() }
        .distinctBy { it.id }
        .sortedWith(compareByDescending<TimelineEntry> { it.timestamp }.thenByDescending { it.id })
        .toList()
    val more = all.size > limit || reads.any { it.second }
    return all.take(limit) to more
}

/**
 * What an attachment offers: Open and Share while its file is on this phone
 * ([onPhone]), and Remove, which takes it off this phone's timeline. One still in the send
 * queue ([queued]) isn't there yet, and offers Cancel.
 */
fun attachmentActions(onPhone: Boolean, queued: Boolean = false): List<AttachmentAction> = buildList {
    if (onPhone) {
        add(AttachmentAction.Open)
        add(AttachmentAction.Share)
    }
    add(if (queued) AttachmentAction.Cancel else AttachmentAction.Remove)
}

private val IMAGE_EXTENSIONS = setOf("jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "bmp", "avif")
private val VIDEO_EXTENSIONS = setOf("mp4", "mkv", "webm", "mov", "3gp", "avi", "m4v")
private val AUDIO_EXTENSIONS = setOf("mp3", "m4a", "aac", "ogg", "opus", "wav", "flac", "amr")

/** How an attachment shows, from its kind and its file's name. */
fun attachmentLook(attachment: ChatAttachment): AttachmentLook {
    val file = attachment.singleTarget
        ?.substringAfterLast('/')
        ?.takeIf { '.' in it }
        ?: attachment.name
    val look = lookOfFile(file)
    return when {
        look != AttachmentLook.File -> look
        attachment.kind == TimelineKind.PHOTO -> AttachmentLook.Image
        attachment.kind == TimelineKind.RECORDING -> AttachmentLook.Audio
        else -> AttachmentLook.File
    }
}

/** What a file is, going by its name's ending. */
fun lookOfFile(name: String): AttachmentLook = when (name.substringAfterLast('.', "").lowercase()) {
    in IMAGE_EXTENSIONS -> AttachmentLook.Image
    in VIDEO_EXTENSIONS -> AttachmentLook.Video
    in AUDIO_EXTENSIONS -> AttachmentLook.Audio
    else -> AttachmentLook.File
}

/** What a tap on an attachment does (#766). */
enum class AttachmentTap {
    /** Opens the chat's picture viewer. */
    View,

    /** Plays the video in the app. */
    Play,

    /** Shows what it offers: Open, Share, Remove. */
    Menu,
}

/** A picture or video on this phone opens in the app; anything else shows its menu. */
fun attachmentTap(look: AttachmentLook, onPhone: Boolean): AttachmentTap = when {
    !onPhone -> AttachmentTap.Menu
    look == AttachmentLook.Image -> AttachmentTap.View
    look == AttachmentLook.Video -> AttachmentTap.Play
    else -> AttachmentTap.Menu
}

/** The shape a large preview takes: the picture's own, kept between tall and wide. */
fun previewRatio(width: Int, height: Int): Float =
    if (width <= 0 || height <= 0) 4f / 3f else (width.toFloat() / height).coerceIn(0.75f, 1.8f)

/**
 * The chat's pictures the viewer goes through, oldest first: those about one
 * file that [onPhone] says is still here.
 */
fun chatPictures(items: List<ChatItem>, onPhone: (String) -> Boolean): List<ChatAttachment> =
    items.filterIsInstance<ChatAttachment>().filter { attachment ->
        val target = attachment.singleTarget
        target != null && attachmentLook(attachment) == AttachmentLook.Image && onPhone(target)
    }

/**
 * What a note offers: anyone's can be copied, whole or in part, and deleted (on both devices).
 * Only this phone's can be edited, and only while a change can reach the other device
 * ([online]) or before the note itself did, and not when that device takes none ([tooOld]).
 */
fun noteActions(note: ChatNote, online: Boolean, tooOld: Boolean): List<NoteAction> = buildList {
    add(NoteAction.Copy)
    add(NoteAction.Select)
    if (note.state == NoteState.Failed) add(NoteAction.Retry)
    if (!note.incoming && !tooOld && (online || note.state != NoteState.Sent)) add(NoteAction.Edit)
    add(NoteAction.Delete)
}

/**
 * Why Send can't be pressed now, or null when it can. A new note waits for the device while it's
 * away, and so does a change to one that waits; a change to [editing] a note the device has would
 * only be made here.
 */
fun composerBlock(online: Boolean, tooOld: Boolean, editing: ChatNote? = null): ComposerBlock? = when {
    tooOld -> ComposerBlock.TooOld
    !online && editing != null && editing.state == NoteState.Sent -> ComposerBlock.Offline
    else -> null
}

/** The draft as it's sent: without blank lines around it or trailing spaces. */
fun noteText(draft: String): String = draft.trimEnd().trimStart('\n', '\r').whole()

/** How many characters [text] is over the limit, or 0. Counted as the core counts them. */
fun charsOver(text: String): Int = (text.codePointCount(0, text.length) - CHAT_MAX_CHARS).coerceAtLeast(0)

/** Whether the draft can be sent: some text, and not too long. */
fun sendable(draft: String): Boolean {
    val text = noteText(draft)
    return text.isNotBlank() && charsOver(text) == 0
}

/** Whether the item at [index] starts a new day, so a day label goes above it. */
fun startsDay(notes: List<ChatItem>, index: Int, zone: TimeZone = TimeZone.getDefault()): Boolean {
    if (index == 0) return true
    val prev = Calendar.getInstance(zone).apply { timeInMillis = notes[index - 1].timestamp * 1000L }
    val cur = Calendar.getInstance(zone).apply { timeInMillis = notes[index].timestamp * 1000L }
    return prev.get(Calendar.YEAR) != cur.get(Calendar.YEAR) ||
        prev.get(Calendar.DAY_OF_YEAR) != cur.get(Calendar.DAY_OF_YEAR)
}

/**
 * Whether files can be attached: to a PC while it takes files, to a phone or tablet while it
 * does. Offline they wait and go once it's back. The two ask different features; a PC never has
 * a phone's.
 */
fun canAttach(online: Boolean, toAndroid: Boolean, has: (String) -> Boolean): Boolean =
    !online || has(if (toAndroid) "pair.files" else "files.send")

/** The draft once [sent] arrived: empty, or what was typed since, which is never thrown away. */
fun draftAfterSend(draft: String, sent: String): String = if (noteText(draft) == sent) "" else draft

/**
 * The chat's box: [text], a new note's or that of the note [editing] is the ID of. The new note
 * being written when an edit starts is [kept], and comes back into the box after it.
 */
data class ChatDraft(val text: String = "", val editing: String? = null, val kept: String = "") {
    fun edit(noteId: String, noteText: String) = ChatDraft(noteText, noteId, if (editing == null) text else kept)

    /** The edit was given up, or its note is gone. */
    fun stopEditing(): ChatDraft = if (editing == null) this else ChatDraft(kept)

    /** [sent] arrived: as a new note, or as a change to the note [noteId]. What was typed since stays. */
    fun arrived(noteId: String?, sent: String): ChatDraft = when {
        noteId == null && editing != null -> copy(kept = draftAfterSend(kept, sent))
        noteId != editing -> this
        else -> ChatDraft(listOf(kept, draftAfterSend(text, sent)).filter(String::isNotEmpty).joinToString("\n"))
    }
}

/** What the list does when its newest item changes. */
enum class ChatArrival { FOLLOW, TELL, STAY }

/**
 * Follows to the newest item when the reader is at the end, or sent it. Reading further up it
 * only tells there's something new, and when the newest one went ([before] is gone from
 * [items] and nothing came) it stays where it is.
 */
fun chatArrival(before: ChatItem?, newest: ChatItem?, items: List<ChatItem>, atEnd: Boolean): ChatArrival = when {
    newest == null -> ChatArrival.STAY
    before == null -> ChatArrival.FOLLOW
    newest.timestamp < before.timestamp || (newest.key != before.key && items.none { it.key == before.key }) ->
        if (atEnd) ChatArrival.FOLLOW else ChatArrival.STAY
    atEnd || !newest.incoming -> ChatArrival.FOLLOW
    else -> ChatArrival.TELL
}
