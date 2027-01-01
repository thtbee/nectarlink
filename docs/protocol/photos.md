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
| `photos.backup` | both | PC: says how its backup of the phone's photos is going, and looks for new ones when asked. Phone: shows that (§2.9) |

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
t = "photos.items"       re = n      b = { items: [ PhotoItem, ... ], limited?: bool }
t = "photos.thumbs"      id = n      b = { ids: [ text, ... ] }
t = "photos.thumbs.list" re = n      b = { thumbs: [ PhotoThumb, ... ] }
t = "photos.get"         id = n      b = { id?: text, ids?: [ text, ... ], shows?: [ text, ... ], jpeg?: bool, backup?: bool, live?: bool }
t = "photos.sending"     re = n      b = { transfer: text }
t = "photos.changed"                 b = {}
t = "photos.backup.now"              b = {}
t = "photos.backup.state"            b = { step: text, videos?: bool, left: uint, copied: uint, held: uint, finished?: int }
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
  edited?:   int,        // When it was last edited (Unix ms), since 0.1.9
  live?:     bool,       // A Live Photo, with a short video of its own, since 0.1.9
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

`limited` (since 0.1.9, left out when false) says the phone's user chose which
photos the app may see (iOS's "Limit Access", Android 14's "Select photos"), so
there are more on the phone than it lists. A PC says so instead of looking
incomplete. Reading a large library, or photos kept in the cloud, can take a
while: a PC waits up to 60 seconds for the answers to this and the other
requests here.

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

`jpeg` (since 0.1.9, left out when false) says the PC keeps the photos and wants
them as JPEG: a HEIC or HEIF photo comes as a JPEG of the same size, with its
date and place, named after it with `.jpg`. Everything else, and a photo the
phone can't convert, comes as it is. Android phones and apps before 0.1.9 send
the files as they are, so here too the PC goes by the file name's extension.

`backup` (since 0.1.9, left out when false) says the PC's photo backup asks, not
its user. A phone that offers `photos.backup` then keeps the transfer out of its
own transfers and Timeline.

`live` (since 0.1.9, left out when false) asks for the video of each Live Photo too.
It comes as a file of its own right after the photo's.

A phone whose photos may have to come from a cloud first **MAY** answer before
it knows whether it can open them. When none can be, it sends `files.cancel` as
above.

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
`PHONE_AWAY`, `BUSY`, `INTERNAL` when it's there but can't be read now.

The file is the one `photos.get` sends without `jpeg` and `shows`: an edited
video with its edits, a slow-motion one as it was filmed. A video that's only in
the phone's cloud is fetched from there first, so the first answer can take
minutes: the PC waits without a limit, and stopping its reads ends the fetch.

### 2.9 `photos.backup.now` and `photos.backup.state`

Since 0.1.9. A PC can keep copying a phone's new photos into a folder of its own.
It does that with the requests above, it alone knows what it has already, and
its user turns it on there. A phone whose system stops the app soon after it's
left shows its user how far that is, and stays awake for it.

The phone asks the PC to look for new photos now with `photos.backup.now`. The PC
sends `photos.backup.state` as an answer, when the phone connects, and whenever it
changes, only to phones that offer `photos.backup`. `step` is one of:

| `step` | Meaning |
|---|---|
| `off` | Turned off on the PC |
| `waiting` | It starts, or goes on, as soon as it can |
| `wifi` | Held back until the phone is near: the PC syncs on Wi-Fi only |
| `looking` | Looking for photos it doesn't have yet |
| `copying` | Copying them: `left` are still to come |
| `done` | Everything it can copy now is copied |
| `denied` | The two don't share photos |
| `full`, `folder` | The backup folder's drive is full; the folder can't be written |
| `failed` | It stopped for another reason, and tries again by itself |

`videos` says whether videos are copied too, `copied` how many items are backed
up, `held` how many couldn't be and are tried again later, and `finished` when
everything there was had last been copied (Unix seconds). It never names the folder
or a file. A phone treats a `step` it doesn't know as `waiting`.

`edited` in a `PhotoItem` is for phones that can't always tell a photo's `size`
before they have its file: a PC copies an item again when it changed.

## 3. Privacy

- Nothing is sent before the user gives the phone app access to photos and
  videos (including Android 14's "Select photos" access, where only the
  chosen items are visible), and only new photos taken from then on are
  announced with `photos.new`.
- Previews, thumbnails and photos are never logged; names neither (v0 §11).

