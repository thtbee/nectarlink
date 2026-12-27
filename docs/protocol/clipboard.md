# Clipboard service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

Copied text (plain and rich HTML/RTF) and images move between paired
devices: a PC sends what the user copies (automatically, unless turned
off), and a phone sends its clipboard when the user asks or automatically
in the background when Elevated is running.

Files on the clipboard are not part of this version.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `clip.write` | phone | Accepts `clip.set` |
| `clip.share` | phone | Sends its clipboard when the user asks |
| `clip.read.auto` | phone | Sends clipboard changes on its own (Elevated) |
| `clip.image` | both | Accepts images (§3) |
| `clip.no_history` | both | Accepts live `no_history` text and images without recording them |

A PC always accepts `clip.set` from a phone the user allows.

## 2. Messages

```
t = "clip.set"   id = n   b = { text: text, ?html: text, ?rtf: text, ?sensitive: bool, ?no_history: bool }
t = "ok"         re = n
```

**`clip.set`** puts `text` (and optional `html` / `rtf` rich text) on the
receiver's clipboard, replacing what's there. `text` is plain text of 1
byte to 512 KiB (UTF-8), always present alongside any rich text; the
combined UTF-8 byte length of `text`, `html` and `rtf` **MUST NOT** exceed
512 KiB, and receivers reply `BAD_MESSAGE` when it does.

Errors: `DENIED` when the user turned the clipboard off for the sending
device (the `clipboard` device toggle), `INTERNAL` when the clipboard
couldn't be written.

## 3. Images

An image travels on its own bidirectional stream (v0 §4), so a large
screenshot never holds up the control stream. Only devices that offer
`clip.image` are sent images. The sender opens the stream and writes:

```
t = "stream"      b = { svc: "clip", op: "image", v: 1 }
t = "clip.image"  b = { mime: text, size: uint, ?no_history: bool }
```

followed by exactly `size` bytes of the image, then finishes its side.
`mime` is `image/png` or `image/jpeg`; senders convert other formats (a
copied bitmap on Windows, a WebP on Android) to PNG. `size` is 1 byte to
32 MiB.

The receiver puts the image on its clipboard and answers on the same
stream with `ok`, or with `error`: `BAD_MESSAGE` for a type or size out of
bounds, `DENIED` as for `clip.set`, `INTERNAL` when the clipboard couldn't
be written. A receiver that refuses early stops reading (QUIC
`STOP_SENDING`) and still sends its answer. The whole exchange times out
after 60 seconds.

Receivers offer the image the way their platform's apps paste it best:
Windows as a bitmap with alpha (`CF_DIBV5`) plus the `PNG` format when a
PNG arrived; Android as a content URI from the app's own provider.

## 4. Rules

- **Consent.** Each device sends and accepts only with the `clipboard`
  toggle on for the other device.
- **Sensitive content isn't sent unless the user opts in.** On Windows:
  clips marked `ExcludeClipboardContentFromMonitorProcessing`, or with
  `CanIncludeInClipboardHistory` set to 0 (what password managers use). On
  Android: clips marked `ClipDescription.EXTRA_IS_SENSITIVE`. With **Sync
  copied passwords** on (off by default), they're sent marked sensitive,
  removed from the receiving clipboard after a minute where Android allows it
  (it lets only the app in front, or Elevated, check what's there), and never kept in
  history.
- **History-only exclusion (`no_history`).** When `no_history` is true on
  `clip.set` or `clip.image`, both the sender and receiver write the clip to
  the active clipboard as usual (without sensitive auto-clearing), but do not
  record it in clipboard history or `Timeline`. These clips go only to a
  connected device offering `clip.no_history` and never wait in the send queue.
- **The newest clip stays.** An image can take a minute, while a text copied after it
  arrives at once. A sender resets the stream of an image it sent by itself as soon as
  something newer goes to that device (from 0.1.8). A receiver numbers clips as they begin
  to arrive, and an image that's complete only after a newer clip was written stays off its
  clipboard; it goes in the history as usual, and the answer is `ok`. It reads one image at
  a time from each device, and puts one at a time on the clipboard.
- **No echoes.** A device does not send text it just received with
  `clip.set` (NectarLink on a PC: for 30 seconds, since other apps put it on the
  clipboard again), and does not send a received image by itself, to any device, also
  not when another app has put it on the clipboard again. Such a copy often has
  other bytes (it was saved as a bitmap or JPEG, made smaller, or lost its
  transparency), so images **SHOULD** be compared by what they show. An image that
  already went to a device isn't sent there again by itself either, until some
  time has passed. NectarLink remembers a received image for 2 minutes and a sent
  one for 30 seconds, longer each time it comes back, and both for 5 seconds only
  (also longer each time) once something else went to that device or came from it.
  That is for each device by itself: not sending an image to one doesn't change when
  it goes to another. An image over 36 megapixels or 32,768 pixels wide is compared
  by its bytes only. It keeps only hashes and averages of an
  image, in memory. What the user sends themselves is always sent.
  Version 0.1.7 and older compare an image's bytes at most, so a device can't
  count on the others to stop one.
- **Smart clipboard context chips (local only).** When a text clip arrives via
  `clip.set` and is not a one-time code (`otp::is_otp_clip`), `nectarlink-core`
  classifies it locally (`clip_kind::classify_clip`) into at most one suggestion
  (`WebLink` → `"Open"`, `StreetAddress` → `"Open in Maps"`, `PhoneNumber` →
  `"Call"`, `TrackingNumber` → `"Track"`, `Email` → `"Email"`). Both apps offer
  that single chip on the received-clip confirmation when `"Suggest actions for
  copied text"` is enabled (on by default).
- Implementations **MUST NOT** log clipboard content (v0 §11); only the
  classified `ClipKind` may be logged.
