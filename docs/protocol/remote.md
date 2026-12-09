# Remote input service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A phone acts as a touchpad, keyboard, presentation remote, and game
controller for a paired PC.

## 1. Capability and permission

| ID | Offered by | Meaning |
|---|---|---|
| `input.inject` | desktop | Accepts pointer, keyboard, and presentation input from a paired phone |
| `input.gamepad` | desktop | Also plugs in a game controller for a phone's `pad` input (§3.1); offered with `input.inject` |
| `input.gestures` | desktop | Also does touchpad `gesture` input (§3.2); offered with `input.inject` on Windows and Linux |
| `input.secure_desktop` | phone, desktop | Supports end-to-end authenticated viewing and control of Windows' secure desktop (`sd.*`, §5); offered by phones/tablets and by Windows PCs that have at least one allowed phone configured in a protected install folder |

Input is governed by the `remote_input` per-device toggle on the PC, which is
**off by default**. While `remote_input` is off for a phone:

- The PC refuses every input from that phone (`DENIED` on control requests;
  datagrams are dropped without injecting anything).
- The first time a phone asks while the toggle is off, the PC prompts the user
  once to allow or decline remote input for that phone. The user can also
  change the toggle at any time in the phone's device settings on the PC.

## 2. Transport

### 2.1 QUIC datagrams (channel tag `0x01`)

Continuous, loss-tolerant motion travels in QUIC datagrams (`RFC 9221`,
[protocol v0 §4](v0.md)) prefixed with the one-byte channel tag `0x01`,
followed by at most 256 bytes of CBOR-encoded `Input`:

```
+--------+-----------------------+
|  0x01  |  CBOR Input (≤ 256 B) |
+--------+-----------------------+
```

If QUIC datagrams are unavailable on a connection, the sender opens a
unidirectional stream with header `{ svc: "remote", op: "motion", v: 1 }` and
sends length-prefixed CBOR `Input` frames there. Pointer motion (`type =
"move"`) **MUST NOT** be sent on the control stream.

Datagram-eligible `Input` variants:

```
{ type: "move",   dx: float32, dy: float32 }
{ type: "scroll", dx: float32, dy: float32 }
{ type: "laser",  on: bool, x?: float32, y?: float32 }
```

### 2.2 Control stream requests

Discrete actions that must arrive, and permission checks when opening the
remote screen, use control-stream requests:

```
t = "remote.check"  id = n  b = {}
t = "ok"            re = n

t = "remote.input"  id = n  b = Input
t = "ok"            re = n
```

**`remote.check`** verifies whether the PC currently accepts remote input from
the sender. If `remote_input` is off, the PC replies with `DENIED` and shows
its one-time prompt if it hasn't already asked for this phone.

**`remote.input`** executes a discrete input action (`button`, `scroll`,
`text`, `key`, `slide`, or `laser`). Sending `type = "move"` in `remote.input`
is rejected with `BAD_MESSAGE`. Errors: `UNSUPPORTED` when the receiver does
not offer `input.inject`, `DENIED` when `remote_input` is off for the sender
or rate-limited, `BAD_MESSAGE` when values are out of bounds or name an
unknown key.

## 3. Input payloads

```
Input =
  | { type: "move",   dx: float32, dy: float32 }
  | { type: "button", button: Button, action: ButtonAction }
  | { type: "scroll", dx: float32, dy: float32 }
  | { type: "text",   text: text }
  | { type: "key",    key: text, mods?: [KeyMod] }
  | { type: "slide",  action: SlideAction }
  | { type: "laser",  on: bool, x?: float32, y?: float32 }
  | { type: "pad",    pad: Pad }
  | { type: "pad_off" }
  | { type: "gesture", gesture: Gesture }

Button       = "left" | "right" | "middle"
ButtonAction = "down" | "up" | "click"
KeyMod       = "ctrl" | "alt" | "shift" | "win"
SlideAction  = "next" | "previous" | "start" | "stop" | "black"
```

- **Pointer motion (`move`):** relative displacement in logical pixels (`dx`
  right, `dy` down), each finite and within `[-4000, 4000]`. Dragging holds a
  button with `button` `down`, sends `move` datagrams, and finishes with
  `button` `up`.
- **Buttons (`button`):** `left`, `right`, or `middle` mouse button `down`,
  `up`, or `click` (press and release). If a session ends or `remote_input` is
  turned off while a button is held down, the PC releases the held button.
- **Scroll (`scroll`):** horizontal (`dx`, positive right) and vertical (`dy`,
  positive down/towards the user or wheel delta; on Windows `dy > 0` scrolls
  up / standard wheel ticks, `dx > 0` scrolls right) in wheel notches
  (fractions allowed for smooth scrolling), each finite and within
  `[-200, 200]`.
- **Text (`text`):** 1 to 256 UTF-8 bytes of printable Unicode text (no control
  characters). Injected as Unicode characters (`KEYEVENTF_UNICODE` on Windows)
  so non-Latin scripts and emojis work regardless of keyboard layout.
- **Keys (`key`):**
  - Named keys: `enter`, `backspace`, `tab`, `escape`, `space`, `left`,
    `right`, `up`, `down`, `home`, `end`, `page_up`, `page_down`, `delete`,
    `f1` to `f12`, `win`.
  - Modified keys: a single ASCII lowercase letter (`a` to `z`) or digit
    (`0` to `9`) when `mods` is non-empty (up to 4 modifiers from `ctrl`, `alt`,
    `shift`, `win`).
  - Named shortcuts (with empty `mods`): `copy` (`Ctrl+C`), `paste`
    (`Ctrl+V`), `cut` (`Ctrl+X`), `undo` (`Ctrl+Z`), `select_all` (`Ctrl+A`),
    `task_view` (`Win+Tab`), `lock` (`Win+L`).
- **Presentation (`slide`):** `next` (next slide), `previous` (previous
  slide), `start` (`F5`), `stop` (`Escape`), `black` (`B`).
- **Laser pointer (`laser`):** when `on` is `true`, `x` and `y` are finite
  fractions of the PC's primary screen (`0.0..=1.0`, left-to-right and
  top-to-bottom). The PC draws a bright dot in a frameless, always-on-top,
  click-through overlay window and fades it out when `on` is `false` or updates
  stop arriving.

### 3.1 Game controller (`pad`, `pad_off`)

Only to a PC that offers `input.gamepad`, under the same `remote_input`
toggle as the rest.

```
Pad = {
  buttons?: uint16,   ; XInput bits, below; 0x0800 is never set
  lt?: uint8, rt?: uint8,                     ; triggers, 0 to 255
  lx?: int16, ly?: int16, rx?: int16, ry?: int16 ; sticks, y positive is up
}
```

`buttons`: `0x0001` up, `0x0002` down, `0x0004` left, `0x0008` right,
`0x0010` start, `0x0020` back, `0x0040` left stick, `0x0080` right stick,
`0x0100` LB, `0x0200` RB, `0x0400` guide, `0x1000` A, `0x2000` B, `0x4000`
X, `0x8000` Y. A missing field is 0.

- Each `pad` carries the whole controller, so it may travel in a datagram:
  one that's lost is made up for by the next. The phone sends it on every
  change and again every 100 ms while its controller is open.
- The first `pad` goes on the control stream. The PC plugs a controller in
  for that phone (an Xbox 360 one on Windows and Linux) and answers `OK`, or
  `UNSUPPORTED` when it can't: on Windows, when the ViGEmBus driver isn't
  installed. A PC without `input.gamepad` answers `UNSUPPORTED` too.
- The PC lets go of every button and centres the sticks when no `pad` has
  come for 1 second, and unplugs the controller after 60 seconds, when the
  phone sends `pad_off` (control stream only), when the link drops, or when
  `remote_input` is turned off. Each phone gets its own controller, up to 4.

### 3.2 Touchpad gestures (`gesture`)

Only to a PC that offers `input.gestures`, under the same `remote_input`
toggle as the rest; control stream only. The phone recognises the gesture
and the PC does what its own touchpad would:

| `gesture` | Phone | Windows | Linux |
|---|---|---|---|
| `search` | three-finger tap | Win+S | Super |
| `notifications` | four-finger tap | Win+N (Win+A before Windows 11) | Super+V (not on KDE) |
| `task_view` | three or four fingers up | Win+Tab | Super (KDE: Meta+W) |
| `show_desktop` | three or four fingers down | Win+D | Super+D |
| `switcher_next`, `switcher_previous` | three fingers right, left | Alt held, Tab / Shift+Tab | the same |
| `switcher_done` | fingers lifted | Alt let go | the same |
| `desktop_next`, `desktop_previous` | four fingers left, right | Ctrl+Win+Right / Left | Ctrl+Alt+Right / Left (KDE: Meta+Ctrl) |
| `zoom_in`, `zoom_out` | two fingers spread, close | Ctrl+wheel | Ctrl+wheel |

The first `switcher_*` opens the app switcher and holds it open; the PC lets
go of Alt on `switcher_done`, after 8 seconds without a `switcher_*`, when
the link drops, or when `remote_input` is turned off.

## 4. Validation and rate limiting

- The PC validates all bounds and key names before touching the OS input APIs.
- Per-peer token buckets bound incoming rates (240 datagrams/s with burst 60;
  60 control requests/s with burst 30).
- Implementations **MUST NOT** log typed `text` (v0 §11).

## 5. Windows secure desktop control (`sd.*`)

Only used when both peers offer `input.secure_desktop` and the PC user has
explicitly opted that phone in via an administrator prompt (default off). When
either peer does not offer `input.secure_desktop`, or the setting is off for
that phone, the PC does not start a secure-desktop session and keeps sending the
existing `mirror.notice` (`pc_secure_screen` / `pc_locked`, see
[mirroring §2](mirror.md)).

### 5.1 Wire messages (control stream, one-way)

All `sd.*` envelopes travel on the paired QUIC control stream as one-way
messages (`id = null`):

```
t = "sd.key"    (PC → phone)   { host_key: bytes(32), bind_sig: bytes(64) }
t = "sd.hello"  (PC → phone)   { session_id: bytes(16), kind: "prompt" | "lock",
                                 width: uint32, height: uint32,
                                 host_key: bytes(32), nonce_h: bytes(32),
                                 eph_pk_h: bytes(32), sig_h: bytes(64) }
t = "sd.join"   (phone → PC)   { session_id: bytes(16), phone_key: bytes(32),
                                 nonce_p: bytes(32), eph_pk_p: bytes(32),
                                 want_video: bool, max_size: uint32,
                                 sig_p: bytes(64) }
t = "sd.packet" (both ways)    { session_id: bytes(16), seq: uint64,
                                 ciphertext: bytes }
t = "sd.end"    (both ways)    { session_id: bytes(16), reason?: text }
```

- **`sd.key`**: announces the PC's SYSTEM Ed25519 public key `host_key` along
  with `bind_sig = Ed25519_Sign(sk_sys, "nectarlink-sd-v1-bind\0" || 0x01 ||
  host_key || phone_key)`. The phone verifies `bind_sig` under `host_key`
  before pinning it. If a different `host_key` is already pinned for that PC,
  the phone never overwrites it silently; it asks the user to confirm the new
  key fingerprint.
- **`sd.hello`** / **`sd.join`**: end-to-end mutually authenticated ephemeral
  X25519 handshake straight between the SYSTEM Winlogon helper and the phone.
  The PC's user-mode process only relays these bytes and cannot forge either
  signature or derive the shared keys:
  - `host_transcript = "nectarlink-sd-v1-host\0" || 0x01 || session_id ||
    kind_tag || be32(width) || be32(height) || host_key || nonce_h || eph_pk_h`
    (`kind_tag = 1` for `prompt`, `2` for `lock`). `sig_h` signs
    `host_transcript` with `sk_sys`.
  - `transcript_hash = SHA-256("nectarlink-sd-v1-full\0" || 0x01 ||
    host_transcript || phone_key || nonce_p || eph_pk_p || u8(want_video) ||
    be32(max_size))`. `sig_p` signs `"nectarlink-sd-v1-full\0" ||
    transcript_hash` with the phone's paired Ed25519 identity key.
  - Both sides compute `dh = X25519(eph_self, eph_peer)` (rejecting all-zero
    output) and derive two 32-byte AES-256-GCM keys via `HKDF-SHA256(salt =
    transcript_hash, ikm = dh)` with info `"nectarlink-sd-v1-h2p"` and
    `"nectarlink-sd-v1-p2h"`.
- **`sd.packet`**: AES-256-GCM ciphertext (16 to 300 KiB) using a 12-byte
  nonce `dir_byte || 0x000000 || be64(seq)` (`dir_byte = 0x01` for
  host-to-phone, `0x02` for phone-to-host) and AAD `"nectarlink-sd-v1-rec\0" ||
  dir_byte || session_id || be64(seq)`. Sequence numbers start at `1` and must
  strictly increase on every verified packet; decryption failures never advance
  the replay watermark.

### 5.2 Encrypted inner payloads (CBOR)

Host to phone (`SdHostPayload`):

```
| { type: "frame", width: uint32, height: uint32, jpeg: bytes }  ; primary monitor JPEG (≤ 256 KiB, max side 1600 px)
| { type: "closed", reason?: text }
```

Phone to host (`SdPhonePayload`):

```
| { type: "grant" }                                      ; user explicitly tapped Allow control on the phone
| { type: "input", input: SdInput }                      ; rejected until a verified Grant arrives
| { type: "video", want_video: bool, max_size: uint32 }  ; max_size in 320..=1600 when want_video is true
| { type: "ping" }
| { type: "close" }

SdInput =
  | { type: "move_rel", dx: float32, dy: float32 }       ; finite, [-4000, 4000]
  | { type: "move_abs", x: float32, y: float32 }         ; normalized [0.0, 1.0] across the primary screen
  | { type: "button",   button: Button, action: ButtonAction }
  | { type: "scroll",   dx: float32, dy: float32 }       ; finite, [-200, 200]
  | { type: "text",     text: text }                     ; 1..=256 UTF-8 bytes, printable only, never logged
  | { type: "key",      key: text, mods?: [KeyMod] }     ; no "win", no Win mod, no Ctrl+Alt+Delete
```

### 5.3 Safety invariants

- The SYSTEM helper rejects `input` until it receives a decrypted, authenticated
  `grant` for the current `session_id` (and never replays a pre-grant packet).
- The SYSTEM helper re-checks that `OpenInputDesktop` is `Winlogon` before every
  frame capture and every `SendInput` call, releases held mouse buttons on exit,
  and exits automatically when `Winlogon` closes, the peer sends `close` or
  disconnects, after 15 s without handshake completion, after 120 s idle, or
  after 300 s total.
