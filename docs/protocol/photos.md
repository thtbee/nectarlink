# Photos service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md) and the
> [files service](files.md); breaking changes are allowed until v1.
> License: CC BY 4.0.

A phone tells its PCs about each photo or screenshot it takes, with a small
preview, so the PC can offer it right away, and lets a PC browse its albums,
photos and videos with thumbnails fetched on demand. Full files come only when
the PC asks, as an ordinary files transfer.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `photos.read` | phone | Announces new photos, lists albums and items, serves thumbnails, and sends full files on request (needs the phone's photos permission) |
| `photos.stream` | phone | Sends a byte range of a photo or video (since 0.1.8, with `photos.read`) |
| `photos.show` | PC | Shows announced photos and the phone's gallery |

A phone announces photos and library changes only to PCs that offer
`photos.show`, and only while both devices allow it (the `photos` device
toggle, on by default, on each side).

## 2. Messages

On the control stream.

```
t = "photos.new"                     b = {
  id:         text,      // The phone's ID for it: 1 to 64 printable ASCII characters
  name:       text,      // A file name, as in files.offer
  size:       uint,      // Bytes
  taken:      int,       // Unix seconds
  screenshot: bool,      // Optional, false when missing
  thumb:      bytes,     // A JPEG preview: at most 96 KiB, at most 512 pixels a side (receivers take up to 2048, which phones before 0.1.7 can send)
}
t = "photos.albums"      id = n      b = {}
t = "photos.albums.list" re = n      b = { albums: [ PhotoAlbum, ... ] }
t = "photos.list"        id = n      b = { album?: text, before?: int, before_id?: text, limit: uint }
t = "photos.items"       re = n      b = { items: [ PhotoItem, ... ] }
t = "photos.thumbs"      id = n      b = { ids: [ text, ... ] }
t = "photos.thumbs.list" re = n      b = { thumbs: [ PhotoThumb, ... ] }
t = "photos.get"         id = n      b = { id?: text, ids?: [ text, ... ], shows?: [ text, ... ] }
t = "photos.sending"     re = n      b = { transfer: text }
t = "photos.changed"                 b = {}
```

```
PhotoAlbum = {
  id:     text,          // Album bucket ID on the phone
  name:   text,          // Display name, e.g. "Camera", "Screenshots"
  count:  uint,          // Number of photos and videos in the album
  cover?: text,          // Newest item's ID, for its thumbnail
}

PhotoItem = {
  id:        text,       // Item ID on the phone (1 to 64 printable ASCII characters)
  name:      text,       // File name, sanitized as in files.offer
  date:      int,        // When it was taken (Unix ms), or else when it was saved
  size:      uint,       // Full file size in bytes
  width:     uint,       // Pixels (0 when unknown)
  height:    uint,       // Pixels (0 when unknown)
  duration?: uint,       // Video duration in milliseconds (absent for photos)
  album?:    text,       // Album bucket ID
}

PhotoThumb = {
  id:   text,            // Item ID
  data: bytes,           // A JPEG thumbnail: at most 96 KiB, ~256 pixels a side
}
```

### 2.1 `photos.new`

Sent once per new photo, to the PCs connected at the time; a PC that
connects later doesn't hear about it. It isn't answered. Phones **SHOULD**
leave out bursts (a camera's burst mode, a downloaded album) beyond the
latest few. A PC drops announcements that break the rules above.

### 2.2 `photos.albums`

Lists the phone's photo and video albums (MediaStore buckets), with each
album's item count and newest item ID (`cover`).

### 2.3 `photos.list`

Lists photos and videos on the phone (or in `album` when given), newest
first by `date`, then in an order of the phone's own that never changes
(Android: by media ID). To get the next page, the PC sends the last item of
the one before as `before` (its `date`) and `before_id` (its `id`); the
phone answers with the items after it in that order, so items sharing a
date are neither skipped nor repeated. With `before` alone, only items
older than `before` come. `limit` is capped at 200, and the phone trims the
page if needed so the frame fits within `MAX_FRAME_LEN`; fewer items than
`limit` means there are no more.

### 2.4 `photos.thumbs`

Fetches small JPEG thumbnails for up to 24 item IDs in one batch. Items
whose thumbnail cannot be generated are omitted from `thumbs` rather than
failing the batch. The PC caches thumbnails on disk and only asks for
items currently visible in the grid.

### 2.5 `photos.get`

Asks for one (`id`) or several (`ids`, up to 200) photos or videos. The
phone answers with the `id` of a files transfer ([files](files.md) §2) and
then reads and sends them in it; the PC finds the file(s) there when the
transfer is done. The answer **MUST NOT** wait for the files to be read, which
takes minutes for many videos.

Items that are gone or can't be read are left out, so fewer files can come than
were asked for. With none to send, the phone answers `NOT_FOUND`, or, when it
only finds out while reading them, sends `files.cancel` with the transfer's `id`.

`shows` (since 0.1.6) says the PC asks to show the items, not to keep them,
and lists the still image formats it can show, as lowercase file extensions
(`jpg`, `png`, `webp`; up to 64 of at most 16 letters and digits each). A
photo in a format not listed (HEIC, HEIF, AVIF or DNG, say) comes as a JPEG of
it, upright, named after it with `.jpg`, where the phone can decode it
(Android 9 and newer); otherwise, and for videos, the file comes as it is.
Without `shows`, files always come as they are. A phone from before 0.1.6
ignores it, so a PC can't count on a JPEG: it tells one by the file name's
extension.

Errors: `NOT_FOUND` when a requested item is gone; `DENIED` when photos or
files are off for the PC.

### 2.6 `photos.changed`

Sent (debounced) when the phone's photo or video library changes so
connected PCs can refresh their album and item lists. It isn't answered.

### 2.7 `photos.delete`

PC to phone: move these items to the phone's trash, where they can still be
restored. `ids` holds up to 24 items, so a PC sends a larger selection in batches. The phone answers `photos.deleted` with
`count`, how many went. Items it couldn't move stay and aren't counted. Moving
without a prompt needs Android 11 or newer and All files access, so otherwise
`count` is 0.
A phone that can offers `photos.trash`; one from 0.1.7 on offers `photos.trash-check`
too, so a PC can tell "can't" from "too old to say" and, for Move (save, then
trash), says why before saving anything. A phone that offers `photos.delete.ask` (the
Google Play build, which has no All files access) opens Android's own "Move to trash?"
on the phone instead and answers 0 at once; once the user confirms, the items go and
`photos.changed` follows. The PC then says to confirm on the phone, and Move saves the
copies before the phone asks.

Android 10 and later blanks the place in photos and videos an app reads without the media
location permission, and gives no error. A phone that sends them whole offers
`photos.place` (since 0.1.8). One that can't offers neither `photos.trash` nor
`photos.delete.ask`, so a PC from 0.1.7 on doesn't Move: that would trash the only whole
original. A PC from 0.1.8 on also doesn't Move from a phone without `photos.place`, which an
older phone app never offers. `photos.delete` by itself works as before.

Errors: `DENIED` when photos are off for the PC, `INTERNAL` when the phone couldn't delete them.

### 2.8 Reading a part of a file

To play a video without copying it first, a PC reads it in ranges from a
phone that offers `photos.stream`, on bidirectional streams of their own, one
read each:

```
stream header  { svc: "photos", op: "read", v: 1 }
t = "photos.read"       id = 1  b = { id: text, offset: uint, length: uint }        // PC to phone
t = "photos.read.meta"  re = 1  b = { size: uint, modified: int, length: uint }     // phone to PC
<length bytes>
```

`size` is the file's size in bytes and `modified` its last change (Unix
milliseconds, 0 when unknown): if either differs from the read before, it is
another file now, and the PC starts over or stops. The phone sends at most
4 MiB (`length` is cut to that, and to the end of the file; past the end it is
0), then the bytes, and finishes the stream. If it can't read them all, it
resets the stream.

Every read goes through the same checks as `photos.get`: the photos and files
switches for the PC, and whether the phone is near it
([proximity](proximity.md)). The phone serves 4 reads for one PC at once. Up to
12 more wait their turn, and any beyond that is answered `BUSY`: the PC asks
again a moment later, a few times. A PC that no longer needs a read stops its
stream, and the phone stops reading. As the phone may ask its user first, for up
to 60 seconds, a PC waits 80 seconds for the answer before it gives up.

Errors: `NOT_FOUND` when the phone has no such photo or video, `BAD_MESSAGE`
for an ID that breaks the rules above, `UNSUPPORTED` when the phone doesn't
offer `photos.stream`, `DENIED` when photos or files are off for the PC,
`PHONE_AWAY`, `BUSY`.

## 3. Privacy

- Nothing is sent before the user gives the phone app access to photos and
  videos (including Android 14's "Select photos" access, where only the
  chosen items are visible), and only new photos taken from then on are
  announced with `photos.new`.
- Previews, thumbnails and photos are never logged; names neither (v0 §11).

