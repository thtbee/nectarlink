# Backup service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A PC keeps a copy of a phone's texts, picture messages and call history
(#755). It only reads: nothing in this service writes to or deletes from the
phone. The PC asks for every row of each set, page by page, keeps the rows it
doesn't have yet, and fetches a picture message's attachments only when the
message is new to it.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `backup.read` | phone | Answers `backup.list` and `backup.part` |
| `backup.show` | PC | Keeps a backup of a phone's texts and calls |

Both devices must allow it: the `backup` device toggle, **off by default**, on
each side. Each set also needs the toggle that shares it, on both sides:
`messages` for texts and picture messages, `calls` for the call history. A
phone offers `backup.read` whatever its permissions; a set Android doesn't let
it read is answered `UNSUPPORTED` (§2.1), so a PC can say which one is left out.

## 2. Messages

On the control stream. Each request is answered with the matching answer or
`error`.

```
t = "backup.list"  id = n   b = { set: "sms" | "mms" | "calls", ? after: int, limit: uint }   // limit 1 to 500
t = "backup.list"  re = n   b = { rows: [ row ] }                                                // increasing id

t = "backup.part"  id = n   b = { id: int, ? offset: uint }
t = "backup.part"  re = n   b = { size: uint, data: bytes }                                      // data: at most 512 KiB

row = {
  id: int,                       // The phone's number for the row (Android's _id), > 0
  cols: { * text => text },      // Every column Android has for the row that isn't empty, as text
  ? addrs: [ { * text => text } ],                  // "mms": the message's address rows
  ? parts: [ { id: int, cols: { * text => text } } ],   // "mms": its part rows
}
```

### 2.1 `backup.list`

Answers up to `limit` rows of `set` whose `id` is greater than `after` (0 when
missing), in increasing `id`. The sets are Android's own tables: `sms` is
`content://sms`, `mms` is `content://mms` with each message's
`content://mms/<id>/addr` rows and `content://mms/part` rows, `calls` is
`CallLog.Calls`. A row carries the columns as Android names them (`address`,
`body`, `date`, `type`, `msg_box`, `number`, `duration`, ...), so a PC keeps
whatever the phone had; columns holding pictures (blobs) are left out.

A PC asks again with `after` set to the last `id` it got, until a page is
empty: the end. A phone answers with fewer rows than `limit` when they wouldn't
fit in a frame (v0 §3), dropping the last ones; a first row too large on its
own loses its largest values until it fits, so every page moves on.

A row has at most 128 columns, each name 1 to 64 bytes with no control
characters and each value at most 256 KiB; a picture message has at most 64
addresses and 64 parts. A phone leaves out what's beyond that. A PC refuses a
page whose rows break these bounds or whose ids don't rise from past `after`.

Errors: `DENIED` when `backup` or the set's toggle is off for the PC,
`UNSUPPORTED` when the phone doesn't offer `backup.read` or Android doesn't let
it read that set (no permission), `INTERNAL` when reading failed.

### 2.2 `backup.part`

A picture message part's bytes, from `offset` (0 when missing): its whole
`size` and up to 512 KiB of `data`; none at the end. Only parts with a file of
their own (their `_data` column isn't empty) have bytes; a text part's words
are in its `text` column. A PC asks again from where it got to until it has
`size` bytes. A part over 64 MiB is answered `FRAME_TOO_LARGE` and isn't backed
up. Errors as for `backup.list`, with the `messages` toggle; a part the phone
can't read (gone, or its file unreadable) is answered `INTERNAL`.

A PC keeps a picture message whose part is too large or answered `INTERNAL` (or
`NOT_FOUND`) without that part's bytes, as it does a text part. `INTERNAL` can
pass (the phone was busy), so the desktop app asks for such a part again in the
next backups, five times in all, and says how many messages miss one. Any other
error, or the phone going away, leaves the whole message for the next backup.

Both messages stay off Bluetooth links, like other bulk families.

## 3. What a PC keeps

A PC keeps each row once. It knows a row by what it says, never by its `id`,
which another phone (or the same one after a reset) reuses:

- a text by its `type`, `date`, `body` and `address`, with a `type` of outbox
  (4), failed (5) or queued (6) counted as sent (2);
- a picture message by its `date`, `m_type` and `tr_id`, its addresses with
  their types, and each part's `ct`, `text`, `cl` and `name`;
- a call by its `type`, `date`, `duration` and `number`;

with numbers compared by their digits (and a leading `+`). Read state and the
like don't count, so a text read on the phone since isn't kept twice. Neither
does where a message is on its way out: a picture message's `msg_box` and its
carrier's `m_id`, set once it's sent, are left out, so a message seen while it
was sending isn't kept again once it's sent. The PC
hashes these with a key of its backup's own (keyed BLAKE3), so the hash doesn't
tell anyone else what a row says.

The desktop app keeps one file per phone, `texts-backup/<device id>.db` in its
data folder. Each row and each attachment is sealed on its own with
AES-256-GCM under a random key, which is kept sealed by Windows DPAPI or the
macOS Keychain; on Linux, which has no such store in NectarLink yet, only file
permissions protect it (the file is 0600). It backs a phone up once a day while
it's connected, and when the user asks. Each set runs on its own: one the phone
fails on is tried again next time while the others still run. A backup that
didn't finish is tried again after an hour, then twice as long each time, up to
once a day. The backup stays when the phone is unpaired, until the user deletes
it; deleting it turns the PC's `backup` toggle off for that phone.

## 4. Saving as a file

A PC can write a backup out as one JSON file the user keeps. It is not
encrypted.

```json
{ "format": "nectarlink.backup", "version": 1, "phone": "Pixel 8", "exported": 1734000000000,
  "sms":   [ { "cols": { "address": "+15550100", "body": "Hi", "date": "1733990000000", "type": "1" } } ],
  "mms":   [ { "cols": { "date": "1733990000", "msg_box": "1" },
               "addrs": [ { "address": "+15550100", "type": "137" } ],
               "parts": [ { "cols": { "ct": "text/plain", "text": "Look" } },
                          { "cols": { "ct": "image/jpeg", "_data": "..." }, "data": "<base64>" } ] } ],
  "calls": [ { "cols": { "number": "+15550100", "date": "1733990000000", "duration": "42", "type": "2" } } ] }
```

Rows are in the order they were backed up. A part's `data` is missing when the
backup doesn't have its bytes.

## 5. Privacy

Numbers, names, text and pictures are never logged (v0 §11).
