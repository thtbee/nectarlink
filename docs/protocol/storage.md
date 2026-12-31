# Storage service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md) and the
> [files service](files.md); breaking changes are allowed until v1.
> License: CC BY 4.0.

Lets a PC browse and mount a phone's shared storage in File Explorer (Windows
Cloud Files API), browse it in the PC app's Files view, or inspect it from the
CLI: folders list on demand, files hydrate when opened via ranged reads, files
dropped in upload with resume, and renames, folder creation and deletions
round-trip to the phone.

The Files view sends nothing beyond these messages. To delete, it sends
`storage.delete` without `confirmed` first, so a photo, video or song goes to
the phone's trash, and sends it again with `confirmed = true` only when the user
was asked to delete for good.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `storage.read` | phone | Lists folders and reads file byte ranges in the phone's shared storage (or folders picked with the Storage Access Framework) |
| `storage.write` | phone | Creates folders, writes/uploads files, renames and deletes entries in the phone's shared storage (or picked SAF folders) |
| `storage.thumb` | phone | Returns small JPEG thumbnails (at most 256 px and 32 KiB) for photos and videos in shared storage or picked SAF folders |
| `storage.mount` | PC | Mounts the phone's shared storage in File Explorer |

Access is guarded by the phone's `storage` per-device toggle (**off by
default**). A PC's toggle of that name only says whether it mounts the phone's
storage; its Files view works without it. While `storage` is off on
the phone for a PC, the phone rejects every `storage.*` request with `DENIED`
and prompts the user once so they can allow that PC.

A PC can offer `storage.read` for folders of its own (Downloads, Documents,
Desktop and Pictures), so a phone can browse them and download from them. That
is guarded by the PC's setting for it and by the `pc_folders` per-device toggle
(**off by default**), not by `storage`. A PC's folders are read only: it doesn't
offer `storage.write` and answers `storage.write`, `storage.mkdir`,
`storage.rename` and `storage.delete` with `DENIED`.

## 2. Relative paths

All paths in `storage.*` messages are UTF-8, `/`-separated, and relative to the
phone's shared storage root:

- `""` (empty string) names the storage root itself (valid in `storage.list`
  and `storage.changed`).
- Non-root paths (`"DCIM/Camera"`, `"Download/report.pdf"`) consist of 1 to 32
  `/`-separated segments, at most 1 024 UTF-8 bytes in total.
- Each segment is 1 to 255 UTF-8 bytes, never `"."` or `".."`, and contains no
  `/`, `\`, NUL (`\0`) or control characters.
- Leading or trailing `/` is rejected.
- The phone resolves paths strictly inside its shared root (rejecting symlinks
  pointing outside the canonical root) and never exposes `/data` or the app's
  private directories.
- With full storage access, the root also lists each mounted SD card or USB
  drive as a folder, named as the phone names it (`"SD card"`, numbered if a
  folder in internal storage has that name). Paths under it are on that
  volume, with the same rules; the folder itself can't be renamed or deleted,
  and a rename between volumes is refused (`INTERNAL`), so the PC copies instead.
  Once the card is out, paths under it are `NOT_FOUND`, also for `storage.write`
  and `storage.mkdir`: no folder of that name is made in internal storage.

## 3. Control-stream messages

```
t = "storage.list"      id = n   b = { path: text, offset?: uint, asks?: uint }
t = "storage.entries"   re = n   b = { entries: [ StorageEntry, ... ], more?: bool, storage?: text, working?: bool }
t = "storage.mkdir"     id = n   b = { path: text }
t = "storage.rename"    id = n   b = { from: text, to: text, replace?: bool }
t = "storage.delete"    id = n   b = { path: text, confirmed?: bool, only_empty?: bool }
t = "storage.thumb"     id = n   b = { path: text }
t = "storage.thumb.data" re = n  b = { data: bytes }
t = "storage.changed"            b = { path: text }
```

```
StorageEntry = {
  name:     text,        // Entry name (single path segment, 1 to 255 bytes)
  size:     uint,        // Bytes (0 for directories)
  modified: int,         // Last-modified timestamp (Unix milliseconds)
  is_dir:   bool,        // True for directories, false for regular files
}
```

### 3.1 `storage.list`

Lists the immediate children of `path` (`""` for the root). Symlinks pointing
outside the shared root and unreadable/private entries are omitted. Entries come
directories first, then by name, ignoring case.

A folder whose entries don't fit one frame (`MAX_FRAME_LEN`) comes in pages:
an answer holds as many as fit, from `offset` (default 0), with `more: true`
when entries follow. The requester asks again with `offset` past the ones it
has, until `more` is absent or false. A device from before paging ignores
`offset` and never sends `more`, so it answers with the first page only, as
it always did; a requester from before paging reads the first page.

The folder is read once for all its pages: those after the first come from the list
the first one was cut from, for as long as they're asked for within a minute of each
other. An `offset` of 0 always reads it anew.

A big folder can take longer to read than a request waits. A requester that can wait
says in `asks` how many times it has asked for this page, this one included. The
answer is then `working: true` with no entries when the folder is still being read
after five seconds, and the requester asks for the same page again, with `asks` one
higher, which waits for the same read. It gives up after 24 times. Without `asks`,
as from devices before 0.1.9, the answer comes once the folder is read; a device
from before 0.1.9 ignores `asks` and never sends `working`.

`storage` (at most 64 bytes) tells the storage the folder is on from another: an
SD card's own ID, or `internal`. Two cards can have the same name, and a file
that's missing from one wasn't deleted from the other. It's absent when the phone
can't say, and from phones before 0.1.9. The PC then counts it as not the same
storage, and leaves a file the user keeps on the PC where it is. It does so for
any storage but `internal`: a failing card can leave files out of its list.

`space` (`{ free: uint, total: uint }`, in bytes, on the first page) says how much
room that storage has. It's absent when the phone can't say, and from phones before
0.1.9. A mount on Linux shows it as its free space.

Errors: `NOT_FOUND` if `path` does not exist or is not a directory; `DENIED` if
`storage` is off or permission is not granted; `BAD_MESSAGE` if `path` is malformed.

### 3.2 `storage.mkdir`

Creates the directory `path` (and any missing parents inside the shared root).
Succeeds if `path` already exists as a directory.

### 3.3 `storage.rename`

Renames or moves `from` to `to` within the shared storage root.

Anything already at `to` refuses the rename, unless `replace` is true and both
`from` and `to` are files: then the file at `to` is replaced, as a rename on a
disk does. A safe save (write a copy beside the file, then rename it over the
file) relies on it. A folder at `to` always refuses. A device from before
`replace` (0.1.6 and earlier) ignores it and refuses.

### 3.4 `storage.delete`

Deletes `path`. On Android 11+, media items indexed by `MediaStore` are moved
to the system trash when possible; otherwise, deletion requires `confirmed =
true` (indicating the user confirmed deletion on the PC, e.g. in File Explorer
or the CLI).

With `only_empty = true`, `path` is deleted only when it's a folder with nothing
in it, not even an entry `storage.list` leaves out; anything else is refused. A
device from before `only_empty` (0.1.7 and earlier) ignores it and deletes the
folder with what's in it, so the requester lists the folder first.

### 3.5 `storage.changed`

Sent by the phone to connected PCs that have listed `path` when files or
subfolders inside `path` change on the phone: at once, and when more changes
follow within 250 ms, once more at the end of that time. Not answered.

### 3.6 `storage.thumb`

Asks the phone for a small JPEG thumbnail (scaled to fit within 256 px on its
longer side, at most 32 KiB) of the photo or video at `path`. Answered with
`storage.thumb.data` carrying the raw JPEG bytes.

Only sent to phones that advertise both `storage.read` and `storage.thumb`, so
older phones are never asked. Gated by the same `storage` per-device toggle,
proximity check, and `remote_files` toggle as `storage.read`, and counted under
the same per-peer storage RPC budget (`MAX_STORAGE_RPCS`).

Errors: `NOT_FOUND` if `path` does not exist or no thumbnail could be generated;
`UNSUPPORTED` if `path` is not a photo or video extension or the phone does not
offer `storage.thumb`; `DENIED` if `storage` is off, permission is not granted,
or `path` escapes the shared root; `BAD_MESSAGE` if `path` is malformed.

## 4. Stream operations (`svc = "storage"`, `v = 1`)

File reads and writes use dedicated bidirectional QUIC streams opened by the PC
so large transfers and ranged hydrations never block the control stream.

### 4.1 `storage.read` (`op = "read"`)

```
PC -> phone:  t = "stream"             b = { svc: "storage", op: "read", v: 1 }
PC -> phone:  t = "storage.read" id=1  b = { path: text, offset: uint, length?: uint }
phone -> PC:  t = "storage.read.meta" re=1  b = { size: uint, modified: int, length: uint }
phone -> PC:  <length raw bytes, then FIN>
```

Reads `length` bytes (or until EOF when `length` is omitted) starting at byte
`offset`. The phone replies with `storage.read.meta` giving the total file
`size`, `modified` time (Unix ms), and the exact `length` of raw bytes that
follow on the stream, or an `error` frame (`NOT_FOUND`, `DENIED`, `BAD_MESSAGE`)
before any raw bytes.

A read that can't go on to its end (the file got shorter, access was taken away,
or for 15 seconds only a relay was left while `remote_files` is off: the rest
waits that long for another path)
resets the stream. Peers before 0.1.8 end it with FIN instead, so a
reader always compares what arrived with `length`.

### 4.2 `storage.write` (`op = "write"`)

```
PC -> phone:  t = "stream"              b = { svc: "storage", op: "write", v: 1 }
PC -> phone:  t = "storage.write" id=1  b = { id: text, path: text, size: uint, modified?: int, replaces?: [ StorageVersion, ... ] }
phone -> PC:  t = "storage.write.accept" re=1  b = { have: uint }
PC -> phone:  <size - have raw bytes starting at offset have, then FIN>
phone -> PC:  t = "storage.write.done"         b = { size: uint, modified: int, actual?: bool }
```

```
StorageVersion = { size: uint, modified: int }   // as in storage.read.meta
```

Uploads a file of `size` bytes to `path`. Like `files` ([files](files.md) §3),
writes are staged by `(peer, id, path, size)` so an interrupted upload retried
with the same `id` resumes from `have` bytes. Once all `size` bytes arrive, the
phone atomically commits the file to `path` (applying `modified` if given) and
sends `storage.write.done`. Its `modified` is the date the file has now, the one
`storage.list` will show, and `actual` is `true` to say so. That can differ from
the one asked for: a folder picked through Android's file picker can't take a
date, and some phones refuse to set one. Phones before 0.1.6 leave `actual` out
and answer with the date asked for, whatever the file kept.

`replaces` (at most 8) names the versions of the file at `path` this upload may
replace, so a file the PC has never seen isn't lost under it. With an empty list
nothing may be there. The phone looks before it accepts, and again right before
it puts the file in its place, and answers `CHANGED` when another version is
there. Without `replaces`, the upload replaces whatever is at `path`. Phones
before 0.1.8 ignore it and always replace, so a PC asks for the version there
first (`storage.read` with `length` 0) and doesn't rely on `replaces` alone.

## 5. Security and privacy

- The phone never exposes `/data` or its own private app directories.
- Every path is validated before touching the filesystem, and canonical paths
  are checked to stay inside the shared storage root (or within the user's
  chosen SAF trees when full storage access is not granted).
- Paths and file contents are never logged (protocol v0 §11).
