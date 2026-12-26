# Chat service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

Two paired devices keep a chat: short notes typed on one show on the other.
Each device keeps its own copy of the chat on its timeline, as an entry of
kind `message`, so history and search work as they do for everything else
the two share. Clearing the timeline and its limits leave the notes: a chat
is cleared by itself, and has its own age limit.

All messages travel on the **control stream** (v0 §4), in order, so an edit
or a delete never overtakes the note it changes.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `chat.messages` | any device of this version | Takes `chat.message`, `chat.edit` and `chat.delete` |

A device sends notes only to a peer that offers `chat.messages`; an app that
doesn't know these messages ignores them (v0 §3.1), so the note would be
lost. When a peer that notes wait for (§3) turns out not to offer it, they
aren't sent, and the app says so.

## 2. Notes

```
ChatMessage = {
  id:   text,   // The writer's ID for the note: 1 to 64 ASCII letters, digits and "-"
  text: text,   // Not blank, at most 8192 characters (Unicode scalar values)
}
```

The writer picks the ID (NectarLink uses 32 random hex digits). IDs are
scoped to the chat between the two devices: the same ID in another chat is
another note.

## 3. Messages

### `chat.message` (request, either way)

Body: `ChatMessage`. Asks the peer to add the note to the chat. The peer
answers `ok` once it's kept, or `error`: `BAD_MESSAGE` when the note isn't
valid, `BUSY` for too many at once, `INTERNAL` when it couldn't keep it.

A note can be written while the two aren't connected. The writer keeps it in
its own chat at once, marked as waiting, and sends what waits when they
connect, one note after another in the order they were written: the next goes
out only after the answer to the one before. The mark goes with the `ok`.
After `BUSY`, `INTERNAL` or no answer it sends the same note again after a
while; after `BAD_MESSAGE`, `UNSUPPORTED` or `DENIED` it shows it as not sent.
(Up to 0.1.7 a note could only be written while connected, and the writer kept
its copy only after the `ok`.)

A sleeping iPhone is woken for a note that waits, if its doorbell is set up, and
takes it in the visit that follows ([doorbell.md](doorbell.md)).

A note goes out again with the ID it had, also after the connection or the app
ended before the `ok`. A note with an ID the chat already has is answered `ok`
and not added again. A device **SHOULD** also remember the last IDs it took
from a peer (NectarLink: 64) and answer `ok` to one it deleted since, so a
note that's sent again doesn't come back.

### `chat.edit` (event, either way)

Body: `{ id: text, text: text }`, the same limits as `ChatMessage`. The new
text of a note the sender wrote. A device changes only a note that the peer
sent in the chat with that peer; anything else is ignored.

### `chat.delete` (event, either way)

Body: `{ id: text }`. Deletes a note in the chat, whichever device wrote it.
An ID the chat doesn't have is ignored.

For a note the peer has, edits and deletes are sent only while it's connected
and aren't queued: an app should change or delete its own copy at once, and
say that a peer that isn't connected keeps its copy.

A note that never went out is changed or deleted by its writer alone: what
goes out is the text it has then, and a deleted one never does. If it went out
without an answer, the peer may have it or not:

- **Changed:** the writer sends `chat.edit` with the new text and then
  `chat.message` with the same ID and text. A peer that has the note changes it
  and one that doesn't ignores the edit and adds the note. The `ok` covers both.
- **Deleted:** the writer sends `chat.delete` once the peer is connected, also
  after a restart, until a `ping` sent after it is answered.

## 4. Privacy

Notes stay on the two devices, on their timelines, like the other entries
there. They travel only over the paired devices' encrypted connection, never
through a server in the clear.
