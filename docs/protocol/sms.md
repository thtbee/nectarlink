# Messages service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A PC reads a phone's text messages (SMS and MMS) and sends texts through
it. The phone keeps the messages; a PC asks for what it shows and keeps the
words only in memory. Pictures, voice notes and people's photos it keeps as
files for up to 90 days, or until its cache is cleared. New-message alerts come from the phone's own notifications
([notifications](notifications.md)), not from this service.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `sms.read` | phone | Lists conversations and messages (needs the SMS permission) |
| `sms.send` | phone | Sends texts when a PC asks |
| `sms.show` | PC | Shows messages, and wants `sms.changed` |
| `sms.sims` | phone | Lists the SIMs it texts from, and sends on the one a PC picks |
| `sms.group` | phone | Sends one group text (MMS) to several numbers when a PC asks |
| `sms.history` | phone | Gives all its conversations page by page, or those with certain people, and looks through all its messages |
| `sms.mark_read` | phone | Marks a conversation's received texts read in the phone's messages when a PC asks (Elevated only) |
| `sms.mark_unread` | phone | Marks a conversation's latest received text unread in the phone's messages when a PC asks (Elevated only) |
| `sms.delete` | phone | Deletes a conversation, or some of its messages, from the phone's messages when a PC asks (Elevated only) |

Both devices must allow it: the `messages` device toggle, on by default,
on each side.

## 2. Messages

On the control stream. Each request is answered with the matching answer
or `error`.

```
t = "sms.threads"   id = n   b = { limit: uint, ? before: place, ? with: [ text ] }   // 1 to 100; before and with only with sms.history, never both
t = "sms.threads"   re = n   b = { threads: [ thread ] }                  // newest first

t = "sms.messages"  id = n   b = { thread: text, ? before: int, limit: uint }
t = "sms.messages"  re = n   b = { messages: [ message ] }               // newest first

t = "sms.search"    id = n   b = { text: text, ? before: place, limit: uint }   // 1 to 100
t = "sms.search"    re = n   b = { found: [ found ], threads: [ thread ] }      // newest first

t = "sms.send"      id = n   b = { to: [ text ], ? body: text, ? attachments: [ attachment ], ? sim: text, ? group: bool }
t = "ok"            re = n

t = "sms.part"      id = n   b = { id: text }
t = "sms.part"      re = n   b = { mime: text, data: bytes }

t = "sms.sims"      id = n   b = { sims: [] }
t = "sms.sims"      re = n   b = { sims: [ { id: text, label: text } ], ? default: text }

t = "sms.mark_read" id = n   b = { thread: text }
t = "ok"            re = n

t = "sms.mark_unread" id = n b = { thread: text, ? message: text }
t = "ok"            re = n

t = "sms.delete"    id = n   b = { thread: text, ? messages: [ text ], ? before: int }   // at most 100 messages; before (ms) with no messages, and only then
t = "ok"            re = n

t = "sms.changed"            b = { ? thread: text }                       // phone → PC

attachment = {
  mime: "image/jpeg" | "image/png" | "image/gif" | "image/webp"
      | "audio/aac" | "audio/mp4" | "audio/m4a" | "audio/mpeg" | "audio/ogg"
      | "audio/amr" | "audio/3gpp" | "audio/wav",
  data: bytes,            // 1 B to 900 KiB
}

thread = {
  id: text,
  addresses: [ text ],    // The other people's numbers; more than one is a group
  ? names: [ text ],      // Their contact names, in the same order ("" when not a contact)
  ? snippet: text,        // The latest message's text, or a description like "Picture"
  date: int,              // The latest message, in Unix milliseconds
  ? unread: uint,         // Messages received and not read, picture messages and group texts too
  ? fresh: uint,          // Of the unread, the new ones not yet seen on the phone (with a notification); absent: all of them
  ? photo: bytes,         // One-person conversations: the contact's photo, a JPEG of at most 16 KiB
}

place = {                 // Where a page ended: its last conversation or message
  date: int,              // Unix milliseconds
  id: text,
}

found = {
  thread: text,           // One of `threads`
  message: text,          // Its id in sms.messages
  date: int,              // Unix milliseconds
  ? outgoing: bool,       // Sent from the phone
  ? text: text,           // A piece of it around what was looked for, about 160 characters
}

message = {
  id: text,
  thread: text,
  ? address: text,        // Who sent it (received), or the recipient (sent)
  ? body: text,
  date: int,              // Unix milliseconds
  ? outgoing: bool,       // Sent from the phone
  ? status: "sent" | "pending" | "failed",
  ? parts: [ { id: text, mime: text, ? size: uint } ],   // Pictures and other attachments
  ? sim: text,           // The SIM it came in on or went out from (an id from sms.sims)
}
```

### 2.1 Reading

`sms.messages` pages back through a conversation: `before` is the oldest
`date` already shown. A phone answers with fewer items than `limit` when
the answer wouldn't fit in a frame (v0 §3), dropping the oldest.

`sms.threads` without more gives the latest conversations. A phone that offers
`sms.history` also gives:

- with `before`, the conversations after that place. Lists run from the newest
  on and, of one date, from the higher number down, so none is left out or given
  twice when dates repeat. An empty answer says there are no more;
- with `with` (at most 20 numbers or addresses, however they're written), the
  conversations with exactly those people, so a PC can go on with one from long
  ago instead of starting an empty one.

A phone from before `sms.history` doesn't know either and would answer with its
latest: a PC doesn't ask it.

`sms.part` fetches an attachment; parts larger than 900 KiB are refused
with `BUSY`.

#### Searching

`sms.search` looks for `text` (at most 256 bytes) in the text of every SMS and in
the text parts of every MMS, and answers with the messages that have it and the
conversations they're in. `%`, `_` and other signs are looked for as they are.
For more, a PC asks again with the `date` and `message` of the last one as
`before`; of one date, an MMS comes before an SMS. An empty `found` says there's no
more. With years of messages it can take a while: a PC waits up to 30 s.

While the phone's user only shares what's new when near
([proximity](proximity.md)), what came in while the phone was away is left out of
a search as it is out of `sms.threads` and `sms.messages`, and doesn't show as
the latest text of a conversation found either.

What is looked for and found is never logged, and a PC keeps it only while it
shows it.

### 2.2 Sending

`sms.send` sends `body` (at most 8 KiB) and/or `attachments` (at most 1 media
attachment, image or voice/audio, each at most 900 KiB) to `to` (1 to 20
numbers). When `attachments` is empty, `body` must not be blank and is sent as
SMS; when one or more attachments are included, the phone sends the message as
MMS (`sendMultimediaMessage`).
Errors: `DENIED` when messages are off for the PC, `UNSUPPORTED` when the phone
doesn't offer `sms.send`, `INTERNAL` when it couldn't send.

With `sim`, a phone that offers `sms.sims` sends on that SIM; without it, or
on a phone that doesn't, the phone's default SIM sends it.
A phone that has other SIMs but no longer this one sends nothing and answers
`INTERNAL`: it never picks another.

Without `group`, or with it false, each number gets its own copy. With
`group: true` and two or more numbers, the phone sends one MMS addressed to all
of them, so everyone sees the replies; a PC sets it only for a phone that
offers `sms.group`, and the phone answers `UNSUPPORTED` when it doesn't. With
one number, `group` changes nothing.

### 2.3 SIMs

`sms.sims` lists the SIMs a dual-SIM phone texts from, in slot order, with
the label its settings show ("SIM 1 · Airtel") and the one it uses without
asking, if any. The body has the same shape as `call.sims`
([calls](calls.md)), at most the same number of SIMs, but its ids are the
phone's SIM subscriptions, not its calling accounts: an id from one list
doesn't mean anything to the other. A PC shows a choice only with two or
more, and by default sends on the SIM the conversation's newest message used.
Phones that don't offer `sms.sims` answer `UNSUPPORTED`.

### 2.4 Marking read

`sms.mark_read` asks the phone to mark the received texts of a conversation
read in its own messages, so the phone's unread count and notification match
what was read on the PC. `thread` is the phone's number for the conversation:
1 to 18 digits, nothing else (anything else is `BAD_MESSAGE`).
Android lets only the default SMS app change the messages store, and a
messaging app keeps its own state besides, so a phone presses the app's own
**Mark as read** button on the conversation's notification (found by its
title, a contact name or a number of the conversation; an app without one has
the notification dismissed). With its Elevated helper running it also marks
the texts and picture messages read in the phone's messages (the shell may write once it allows
itself the SMS write app-op for the one change, then restores the mode it read first). A phone offers
`sms.mark_read` with notification access or a running helper; one that
doesn't answers `UNSUPPORTED`. The PC sends it only if the user turned on
**Sync read state with the phone** (once called **Mark texts read on the phone**), which is off by default.

### 2.5 Marking unread

`sms.mark_unread` asks the phone to mark a received text of a conversation
unread in its own messages: `message` (an id from `sms.messages`, `sms:` or
`mms:` and digits) if given, else the conversation's latest received text, text
or picture message. The user said marking that one is enough: the phone shows
the conversation unread, with one unread text. `thread` is a number as in §2.4,
anything else (and a `message` that isn't an id) is `BAD_MESSAGE`.

Only the Elevated helper can do it, in the same way as the shell's marking read
(§2.4): the phone's messages take writes from the default SMS app, and from the
shell once it allows itself the SMS write app-op for the one change, which it
puts back as it was. The phone reads the message back and answers `ok` only
when it reads unread, because the messages store ignores a write it doesn't
allow without saying so; any other failure is `INTERNAL`. A phone that offers
`sms.mark_unread` has the helper running (and may read texts); one that doesn't
answers `UNSUPPORTED`. A PC sends it only if the user turned on **Sync read
state with the phone**, the same setting that sends `sms.mark_read`, which is off
by default.

A messaging app such as Google Messages keeps its own state besides the phone's
messages, so its badge may not change in every app; the phone's messages
database does.

### 2.6 Deleting

`sms.delete` asks the phone to delete a whole conversation (no `messages`), or
only the messages named, from its own messages, texts and picture messages
(`sms:12`, `mms:7`, as `sms.messages` lists them; at most 100, anything else is
`BAD_MESSAGE`). It cannot be undone and is **sent only when the user chooses it
for that deletion**: a PC shows the choice each time and never sends it by
default or for something else. A list of `messages` that is empty is a whole
conversation, so a PC that names messages sends none rather than an empty list.

As with §2.5, only the Elevated helper does it, one change at a time, with
nothing but numbers in the shell's commands: a conversation is
`content delete` by its `thread_id` on both the texts and the picture messages,
and messages by their numbers and the `thread_id`, so a number of another
conversation deletes nothing.

A whole conversation must carry `before`, the date (ms) of its newest message
the PC showed (the conversation's date from `sms.threads`, or the newest message
of it the PC has open, whichever is later). The phone deletes only what is dated
up to the end of that second: the conversation list keeps its date to the
second, rounded down, while a text keeps its own milliseconds, so the newest
text shown is usually a little after the date the list gave. Texts go up to
`before / 1000 * 1000 + 999`, picture messages (dated in seconds) up to
`before / 1000`. A text that arrived later stays, because the user never saw it.
`before` is a positive number; a whole conversation without it, or `before` with
`messages` (which name exactly what goes), is `BAD_MESSAGE`, so there is no
delete without a bound.

The phone reads back and answers `ok` only when
nothing it was asked to delete remains; the phone's messages drop an emptied
conversation. A failure, for instance a phone whose messages the shell cannot
write, is `INTERNAL`; `DENIED` when messages are off for the PC; `UNSUPPORTED`
from a phone that doesn't offer `sms.delete`.

The phone gives its shell up to 30 s for the change, then reads it back, so a PC
waits longer than for an ordinary request (45 s for `sms.mark_unread` and
`sms.delete`): giving up first would report a phone that did delete as not
connected.

A PC answers a failure in plain words and keeps what it did on its own side.

### 2.7 What a PC keeps to itself

`sms.mark_read`, `sms.mark_unread` and `sms.delete` are all the protocol has for
changing the phone's messages. What a PC keeps itself, where the phone can't or the
user didn't choose to (a delete on this PC only, or a conversation marked unread on a phone
that doesn't offer it), is by conversation (the phone's
`thread`) and message (`id`) and as of the date of the latest message at the time, so a
newer message shows again. It sends nothing to the phone for it, and drops it when the
phone is unpaired. There is no archive: Android has no API for it, so a PC doesn't offer one.
(A PC can keep a read-only copy of the phone's texts, which the user keeps or deletes;
that is the [backup service](backup.md), not an archive.)

### 2.8 Changes

The phone sends `sms.changed` to PCs that offer `sms.show` when its
messages change (a text arrived or was sent), with the conversation when
it knows it. PCs then ask again for what they show.

## 3. Limits of this version

- Without the Elevated helper, phones can't change the messages store for
  other apps: Android lets only the default SMS app write to it.
- Android 15 and later keep texts with one-time codes from other apps for
  a few hours; such conversations look empty in the meantime.

## 4. Privacy

Numbers, names, text and pictures are never logged (v0 §11).
