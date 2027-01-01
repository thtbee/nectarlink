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
| `input.rumble` | phone | Vibrates as a game on the PC asks the phone's controller to (`remote.rumble`, §3.1) |
| `input.gestures` | desktop | Also does touchpad `gesture` input (§3.2); offered with `input.inject` on Windows and Linux |
| `input.positions` | desktop | Also types a key by where it is on the keyboard for `press` input (§3.4); offered with `input.inject` on Windows, and on Linux where key codes can be sent (uinput, X11, or a Wayland desktop with the RemoteDesktop portal) |
| `input.hold` | desktop | Also keeps keys and mouse buttons down for `hold` input, and takes the keys that came with it (§3.5); offered with `input.inject` on Windows and macOS, and on Linux where `input.positions` is |
| `input.magnifier` | desktop | Also zooms its screen with its magnifier for `magnify` input (§3.3); offered with `input.inject` on Windows, and on Linux under GNOME or KDE Plasma |

Input is governed by the `remote_input` per-device toggle on the PC, which is
**off by default**. While `remote_input` is off for a phone:

- The PC refuses every input from that phone (`DENIED` on control requests;
  datagrams are dropped without injecting anything).
- The first time a phone asks while the toggle is off, the PC prompts the user
  once to allow or decline remote input for that phone. The user can also
  change the toggle at any time in the phone's device settings on the PC.
- A prompt nobody answered closes after a minute. The PC shows it again when
  the phone starts anew: its first request after 4 seconds without one, or
  after 10 minutes if the connection was lost in between. A phone that keeps
  asking (its remote is still open) doesn't bring it back.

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
its one-time prompt if it hasn't already asked for this phone (or nobody
answered, §1).

**`remote.input`** executes a discrete input action (`button`, `scroll`,
`text`, `key`, `slide`, `laser`, or one of §3.1 to §3.5). Sending `type = "move"` in `remote.input`
is rejected with `BAD_MESSAGE`. Errors: `UNSUPPORTED` when the receiver does
not offer `input.inject`, `DENIED` when `remote_input` is off for the sender
or rate-limited, `BAD_MESSAGE` when values are out of bounds or name an
unknown key.

### 2.3 What's typed too late

A computer whose own keyboard types on the device beside it (`mirror.md` §4.1)
adds `typed: uint32` to a `remote.input` of type `text`, `key` or `press`, and to
a `mirror.input` of type `text` or `key`: when it was pressed, in milliseconds of
its own steady clock, wrapping around. Only the differences count.

The receiver doesn't type one that took over 2 seconds longer than the quickest
one of that connection. A `remote.input` is answered with `ok` all the same: it's
done. It never drops them for more than a second in a row: if they still look
late then, a clock has jumped (one device slept), and it starts over with the one
that came. The sender drops what waited over 2 seconds on its side.

Older versions send no `typed`, and ignore it. The phone's touchpad and keyboard
for a PC, and the keys in a mirrored window, don't send it either.

## 3. Input payloads

```
Input =
  | { type: "move",   dx: float32, dy: float32 }
  | { type: "button", button: Button, action: ButtonAction }
  | { type: "scroll", dx: float32, dy: float32 }
  | { type: "text",   text: text }
  | { type: "key",    key: text, mods?: [KeyMod] }
  | { type: "press",  at: uint16, mods?: [KeyMod], altgr?: bool, caps?: bool }
  | { type: "slide",  action: SlideAction }
  | { type: "laser",  on: bool, x?: float32, y?: float32 }
  | { type: "pad",    pad: Pad }
  | { type: "pad_off" }
  | { type: "gesture", gesture: Gesture }
  | { type: "magnify", action: "in" | "out" | "off" }
  | { type: "hold",   n: uint32, keys?: [text], buttons?: [Button] }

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
  positive scrolls down, on every kind of PC) in wheel notches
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
  - Only to a PC that offers `input.hold`, with or without `mods`: `insert`,
    `print_screen`, `volume_up`, `volume_down`, `volume_mute`,
    `media_play_pause`, `media_next`, `media_previous`, and the signs `-`, `=`,
    `[`, `]`, `;`, `'`, `,`, `.`, `/`, `\` and `` ` `` as themselves, and a
    letter or digit with empty `mods`. Any other PC refuses them, so a phone
    doesn't send them there, and sends a letter on its own as `text`.
  - Named shortcuts (with empty `mods`): `copy` (`Ctrl+C`), `paste`
    (`Ctrl+V`), `cut` (`Ctrl+X`), `undo` (`Ctrl+Z`), `select_all` (`Ctrl+A`),
    `task_view` (`Win+Tab`), `lock` (`Win+L`).
  - A Mac holds Command for `ctrl`, Control for `win` and Option for `alt`, so
    a shortcut a phone sends does there what it does on Windows. A PC whose user
    picked other keys for a Mac beside it names the modifiers that press them:
    the wire and the Mac stay the same.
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
- For 500 ms after it unplugged a phone's controller, the PC ignores that
  phone's `pad` datagrams: they were still on their way. One on the control
  stream plugs a controller in at once.
- While it plays, the phone sends `remote.check` every 2 seconds: `DENIED`
  tells it that `remote_input` was turned off, which datagrams can't.

**Rumble.** When a game makes the controller vibrate, the PC tells the phone
whose controller it is, if that phone offers `input.rumble`, on the control
stream and without an answer:

```
t = "remote.rumble"  b = Rumble

Rumble = {
  strong?: uint8,   ; the heavy, slow motor, 0 to 255
  weak?: uint8      ; the light, quick one
}
```

- Each one replaces the last; a missing field is 0, and both at 0 is still.
- The PC sends one on every change and again about every 250 ms while either
  motor runs. It leaves one out rather than wait on a busy link, so the phone
  stops by itself when none has come for 1 second.
- One that a game leaves unchanged for 10 seconds ends: the PC sends 0 for both
  and nothing more until the game sets the motors to something else.
- The phone plays it only while its controller for that PC is open, and only
  if its user left Rumble on. It takes `remote.rumble` from a PC only.
- On Windows it comes from ViGEmBus, on Linux from the force feedback of the
  `/dev/uinput` device (`FF_RUMBLE`).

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
the link drops, or when `remote_input` is turned off. A Mac whose keyboard is
on the PC (mirror.md §4.1) sends them for Command+Tab, and `switcher_done` when
Command is let go.

### 3.3 Screen magnifier (`magnify`)

Only to a PC that offers `input.magnifier`, under the same `remote_input`
toggle as the rest; control stream only. The whole of the PC's screen is
zoomed around the pointer, as a desk-side "zoom the monitor" remote does;
it isn't the zoom inside a mirror view.

| `action` | What the PC does |
|---|---|
| `in` | Zooms in one step (1.5x, 2x, 3x, 4x, 6x, 8x), turning the magnifier on |
| `out` | Zooms out one step; the last step turns it off |
| `off` | Back to normal size at once |

While zoomed, the view follows the pointer, so `move` input pans it.

- **Windows:** the Magnification API's full-screen transform, eased
  between steps and kept on the pointer. Where the API is refused, the PC
  steps Windows' Magnifier with its keys (Win+Plus, Win+Minus, Win+Esc).
- **Linux:** GNOME's magnifier (`org.gnome.desktop.a11y.magnifier`
  `mag-factor`, and `org.gnome.desktop.a11y.applications`
  `screen-magnifier-enabled`), or KWin's Zoom effect through its own
  shortcuts (`view_zoom_in`, `view_zoom_out`, `view_actual_size`). Not
  offered on other desktops.
- **macOS:** not offered. (A Mac takes pointer and keys once the user allowed
  NectarLink to use the mouse and keyboard, and answers `ACCESSIBILITY_REQUIRED` until then.)

A PC that offers it but can't zoom right now (KWin's Zoom effect off)
answers `UNSUPPORTED`; a phone says the magnifier isn't available on that
PC rather than doing nothing. A phone sends `magnify` only to a PC that
offers it: a PC from before it would refuse the whole input. The PC puts
its screen back to normal size when it quits.

### 3.4 Keys by position (`press`)

Only to a PC that offers `input.positions`, under the same `remote_input`
toggle as the rest; control stream only. Another PC's keyboard types with it
([mirroring](mirror.md) §4.1): the sender says which key was pressed, and the
receiving PC's own keyboard language says what it does, dead keys and input
methods included. To a PC that doesn't offer it, what the key types on the
sender goes as `text`.

- **`at`** is the key's scan code (set 1), plus `0xE000` for one that comes
  after an `E0`. Only keys whose meaning is a language's: the digits' row, the
  letters and signs (`0x02`-`0x0D`, `0x10`-`0x1B`, `0x1E`-`0x29`,
  `0x2B`-`0x35`, `0x56`), Space (`0x39`), the number pad (`0x37`,
  `0x47`-`0x53`, `0x59`, `0x7E`, `0xE035`), the Japanese and Korean ones
  (`0x70`-`0x73`, `0x79`, `0x7B`, `0x7D`, `0xF1`, `0xF2`), Caps Lock (`0x3A`),
  and the modifiers (`0x1D`, `0xE01D`, `0x2A`, `0x36`, `0x38`, `0xE038`). Any
  other is `BAD_MESSAGE`. Enter, the arrows, the function keys and the like
  stay `key`, and so does a letter or digit with Ctrl, Alt or Win: a shortcut
  goes by its letter, wherever that is on the other keyboard.
- Each `press` is the whole key, down and up. Nothing stays held on the
  receiver, and a key held down is one `press` for each repeat.
- **`mods`** are held during it, `alt` being the left Alt. **`altgr`** holds
  the right Alt, which is AltGr where the receiver's language has one.
- The number pad's `0x47`-`0x53` are its digits and its point, whatever Num
  Lock is on the receiver. With Num Lock off the sender sends the arrows and
  the rest as `key`.
- **`caps`** says that Caps Lock is on, on the sender's keyboard; for Caps Lock
  itself, that it is after this press. The receiver turns its own over to
  match when that keyboard first types there and when it changes, once each
  time, and back to how it was once the mouse leaves (`pointer.leave`, or the
  session ends), unless someone changed it there since.
- A modifier as `at` is one pressed with nothing else. With one other in
  `mods` it's Alt+Shift or Ctrl+Shift, which switch the language. On its own
  it's Shift, Ctrl or the right Alt, for an input method: the receiver leaves
  it out where its language does nothing with it.
- Implementations **MUST NOT** log `at`: it is what was typed.

### 3.5 Keys and buttons that stay down (`hold`)

Only to a PC that offers `input.hold`, under the same `remote_input` toggle as
the rest; control stream only.

Each `hold` is **everything** the phone has down on that PC now. The phone sends
one on every change and again every 100 ms while anything is down, and an empty
one once nothing is.

- **`n`** counts up by at least 1 with each `hold` of a session. The PC ignores one
  whose `n` isn't higher than the last, and any from a session that ended, so a
  late one never presses a key again.
- **`keys`**, at most 8: the named keys of `key` (`enter` to `win`, the ones that
  came with `input.hold`, and the signs), the letters `a` to `z` and digits `0`
  to `9`, and `ctrl`, `alt` and `shift`. No shortcut names. A letter is that
  letter's key on the PC's keyboard language, and a digit the key it's printed
  on, with Shift and Ctrl as on that keyboard. A sign gets the Shift or AltGr it
  takes there, for that key alone. A name the PC doesn't know, or a key it
  doesn't have, is left out and the rest counts. On a Mac the modifiers are the
  ones `key` has: `ctrl` is Command, `win` Control and `alt` Option.
- **`buttons`**, at most 3: mouse buttons. One the PC doesn't know is left out too.
- More than that is `BAD_MESSAGE`, and changes nothing.
- The PC answers `OK` once it took it, before the keys are down. The phone doesn't
  wait for that before it sends what comes next.
- The key pressed last repeats while it's down, as on the PC's own keyboard, with
  the delay and rate set there: the phone sends no repeats. Modifiers, Print
  Screen, mute and the media keys don't.

The PC lets go of everything a phone holds:

- when a `hold` hasn't come for 1 second. If the phone still holds it after
  that, a later `hold` presses it again: not the first one, nor any within 50 ms
  of it, which may have waited on a stalled link;
- when the link drops, the phone is unpaired, or `remote_input` is turned off;
- when NectarLink on the PC quits. Where the system leaves a key down after
  the program that pressed it is gone (Windows, macOS, X11), a crash has to be
  covered as well;
- on Windows, at the lock screen, a UAC prompt or Ctrl+Alt+Del, and when an
  administrator's window comes to the front: input doesn't get through there,
  releases neither, so the PC lets go as soon as it does again. What was held
  then stays up until the phone lets go of it and presses it anew.

A key is down while any phone holds it: one letting go never lets go of
another's. Other input (`key`, `press`, `text`, `gesture`) uses a modifier that's
held and leaves it down, and `button` `up` and another PC's mouse leave a held
button alone.

Implementations **MUST NOT** log `keys`: they are what was typed.

## 4. Validation and rate limiting

- The PC validates all bounds and key names before touching the OS input APIs.
- Per-peer token buckets bound incoming rates (240 datagrams/s with burst 60;
  500 control requests/s with burst 500).
- Implementations **MUST NOT** log typed `text`, a `press`'s key or a `hold`'s
  keys (v0 §11).
