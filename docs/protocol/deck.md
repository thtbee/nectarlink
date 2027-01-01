# Deck service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

The phone acts as a macro pad for a paired PC, showing pages of large tiles
that trigger PC actions and reflect live PC state (playing/paused media,
speaker volume and mute, microphone mute).

The PC owns the Deck layout and action definitions: the phone receives only
page and tile display metadata (`id`, `label`, `icon`, `color`, `kind`, and
the ID of a tile's picture) and
triggers actions by sending `deck.press { tile }` with the tile ID. The phone
never sends commands, file paths, or URLs.

## 1. Capability and permissions

| ID | Offered by | Meaning |
|---|---|---|
| `deck.actions` | desktop | Shares its Deck layout (`deck.layout`) and live state (`deck.state`) and accepts `deck.press` requests (`input.deck`) |
| `pc.audio` | desktop | Reports active audio output devices in `deck.state` and accepts `pc.audio.set` requests (`media.pc_audio`) |
| `pc.audio.outputs` | desktop | Lists its audio outputs with each one's volume and mute while a phone looks, and changes one's volume or mute (§2.8, #1731) |
| `pc.brightness` | desktop | Lists its screens with each one's brightness while a phone looks, and changes it (§2.9); Windows and Linux |
| `pc.radios` | desktop | Reports its Wi-Fi and Bluetooth in `deck.state` and accepts `pc.radio.set` requests (#636) |

- **Per-device toggles on the PC:**
  - `remote_input` (**off by default**): required for all `deck.press` requests (and accepted alongside `pc_actions` for `pc.audio.set`). When a paired phone presses a tile or calls `remote.check` while `remote_input` is off, the PC refuses with `DENIED` and emits a one-time consent prompt (`RemoteInputRequested`) for that phone.
  - `commands` (**off by default**): additionally required for tiles whose `kind` is `"run_command"`, or that have `needs_commands`. Even when `remote_input` is on, pressing such a tile while `commands` is off for that phone is refused with `DENIED`.

## 2. Messages

Control messages run on the control stream; low-latency PC speaker audio frames
use QUIC datagrams (`NLPA`) with `audio.pcm` on the control stream as a
fallback for larger frames.

```
t = "deck.layout"   b = DeckLayout                              // PC → phone, no reply
t = "deck.state"    b = DeckState                               // PC → phone, no reply
t = "deck.press"    id = n  b = { tile: text }                  // phone → PC
t = "deck.image"    id = n  b = { id: text }                    // phone → PC, answered with deck.image.data
t = "pc.audio.set"  id = n  b = { volume?: uint, muted?: bool } // phone → PC
t = "pc.outputs.watch" id = n  b = { on: bool }                 // phone → PC
t = "pc.outputs"    b = { outputs: [PcOutput] }                 // PC → phone, no reply
t = "pc.output.set" id = n  b = { id: text, volume?: uint, muted?: bool } // phone → PC
t = "pc.backlights.watch" id = n  b = { on: bool }                // phone → PC
t = "pc.backlights"   b = { backlights: [PcBacklight] }             // PC → phone, no reply
t = "pc.backlight.set" id = n  b = { id: text, brightness: uint } // phone → PC
t = "audio.pcm"     b = AudioPcmFrame                           // PC → phone, no reply
t = "ok"            re = n
```

### 2.1 `deck.layout`

Sent by a PC that offers `deck.actions` when a session starts and whenever the
user edits the Deck on the PC.

```
DeckLayout = {
  pages: [DeckPage],        // 1..=8 pages
}

DeckPage = {
  id:    text,              // 1..=64 ASCII alphanumeric / '_' / '-' / '.', unique per layout
  name:  text,              // 1..=64 UTF-8 bytes, no control chars
  tiles: [DeckTile],        // 0..=24 tiles
}

DeckTile = {
  id:    text,              // 1..=64 ASCII alphanumeric / '_' / '-' / '.', unique across the layout
  label: text,              // 1..=64 UTF-8 bytes, no control chars
  icon:  text,              // from the fixed icon set (§2.5)
  color: text,              // from the fixed color set (§2.5)
  kind:  text,              // action kind (§2.5); never contains paths, URLs, or commands
  needs_commands: bool?,    // true when pressing it runs a shell command although its kind
                            // isn't "run_command" (a "macro" with a command step); left out when false
  image: text?,             // the ID of the picture shown instead of the icon (§2.7); left out when none
}
```

A phone drops, one by one, tiles whose `kind` it doesn't know, and keeps the
rest of the layout: kinds can be added without breaking older phones. Unknown
fields are ignored.

### 2.2 `deck.state`

Sent by a PC that offers `deck.actions` or `pc.audio` when a session starts and
whenever the PC's media playback state, speaker volume/mute, microphone mute
state, or active audio output devices change.

```
DeckState = {
  playing:         bool,                 // PC media is currently playing (`media_play_pause` tiles)
  volume:          uint,                 // PC master speaker volume, 0..=100 (`volume_*` tiles and phone audio slider)
  muted:           bool,                 // PC speaker is muted (`volume_*` tiles and phone audio bar)
  mic_muted?:      bool,                 // default PC microphone is muted (`mic_mute` tiles); omitted when no capture device exists
  output_devices?: [AudioOutputDevice],  // active PC playback endpoints (0..=32)
  toggles_on?:     [text],               // IDs of the "toggle" tiles that are on (0..=192); omitted when none are
  wifi?:           bool,                 // the PC's Wi-Fi is on; omitted when it has none or can't tell
  bluetooth?:      bool,                 // the PC's Bluetooth is on; omitted when it has none or can't tell
  locked?:         bool,                 // the PC's session is locked; omitted when the PC can't tell (#1341)
}

AudioOutputDevice = {
  id:         text,                      // 1..=256 UTF-8 bytes, no control chars
  name:       text,                      // 1..=128 UTF-8 bytes, friendly endpoint name
  is_default: bool,                      // true for the current default multimedia render endpoint
}
```

### 2.3 `deck.press`

Asks the PC to run the action bound to `tile`.

```
DeckPress = {
  tile: text,               // 1..=64 ASCII alphanumeric / '_' / '-' / '.'
}
```

Errors:
- `BAD_MESSAGE` when `tile` is empty, longer than 64 bytes, or contains disallowed characters.
- `UNSUPPORTED` when the PC does not offer `deck.actions`.
- `DENIED` when `remote_input` is off for the phone, or when the tile's `kind` is `"run_command"` or it has `needs_commands`, and `commands` is off for the phone.
- `NOT_FOUND` when no tile with ID `tile` exists in the PC's current Deck layout.
- `INTERNAL` when the platform action fails on the PC.

### 2.4 `pc.audio.set` and `audio.pcm`

Sets the PC's master speaker volume (`0..=100`), mute state, and/or default
audio output, then pushes the updated `deck.state`. Sentinel volume values
`200` (`PHONE_SPEAKER_OFF`) and `201` (`PHONE_SPEAKER_ON`, with `muted`
omitted) stop or start streaming the PC's loopback audio to the phone
("Use phone as speaker").

```
PcAudioSet = {
  volume?: uint,            // 0..=100, or 200 (stop phone speaker) / 201 (start phone speaker)
  muted?:  bool,
  output?: text,            // an `id` from DeckState.output_devices: make it the default output
  keys?:   bool,            // the phone's volume buttons asked for volume or muted (#643)
}

AudioPcmFrame = {
  sample_rate: uint,        // 8000..=96000 Hz
  channels:    uint,        // 1..=2
  pcm:         bytes,       // signed 16-bit little-endian interleaved PCM (<= 64 KiB, multiple of 2 * channels)
}
```

At least one of `volume`, `muted`, or `output` must be present. `output` follows
the `AudioOutputDevice.id` rules (1..=256 UTF-8 bytes, no control characters).
Windows sets it as the default for apps and system sounds (console and
multimedia roles), Linux with `wpctl set-default` or `pactl set-default-sink`,
macOS with CoreAudio's default output device. Windows has no public way to do
it; where it refuses, the PC answers `INTERNAL` and nothing changes.
A PC that doesn't know `output` sees an empty request and answers `BAD_MESSAGE`.

`keys` (left out when false) says the phone's volume buttons asked for the
change, not a slider. A Windows PC then presses its own volume keys
(`VK_VOLUME_UP`, `VK_VOLUME_DOWN`, `VK_VOLUME_MUTE`) toward the asked level,
so Windows shows its volume pop-up, and sets the level directly when Windows
takes no notice of them. Other PCs, and PCs from before it, set the level. It
means nothing with the phone speaker values `200` and `201`.

While phone speaker streaming is active, small PCM frames (`<= 960` bytes) are
sent as QUIC datagrams (`[b"NLPA": 4B][sample_rate: u32 LE][channels: u8][0: u8][pcm]`),
and larger frames fall back to `audio.pcm` on the control stream. The phone
accepts incoming `audio.pcm` and `NLPA` frames only when its `media` toggle is
enabled for the PC.

Errors for `pc.audio.set`:
- `BAD_MESSAGE` when `volume`, `muted`, and `output` are all omitted, `volume` is not in `0..=100 | 200 | 201`, or `output` is invalid.
- `UNSUPPORTED` when the PC does not offer `pc.audio` or `deck.actions`.
- `DENIED` when both `pc_actions` and `remote_input` are off for the phone (for volume/mute), or when `media` is off for `volume = 201`.
- `INTERNAL` when the audio endpoint update fails on the PC.

### 2.5 Action kinds, icons, and colors

- **Action kinds (`kind`):**
  - Media: `"media_play_pause"`, `"media_next"`, `"media_previous"`
  - Volume: `"volume_up"`, `"volume_down"`, `"volume_mute"`
  - Microphone: `"mic_mute"`
  - System & windows: `"lock_pc"`, `"show_desktop"`, `"switch_window"`, `"screenshot"`
  - `"screen_off"` turns the PC's screens off without putting the PC to sleep.
    The PC uses the same check as `pc.power.screen-off` before offering it in the
    editor or sharing a tile that uses it, including a macro or toggle.
    No extra capability is needed: phones send only the tile ID. Older phones
    skip the standalone kind and can still press a macro or toggle they know.
  - Screen magnifier ([remote input](remote.md) §3.3): `"zoom_in"`, `"zoom_out"`, `"magnifier_off"`. A PC that can't zoom right now answers the press with an error. A phone that doesn't know these kinds drops the tile.
  - `"touchpad"` (#1704) opens a small touchpad for the PC on the phone, over its Deck. The phone never sends
    `deck.press` for it: the pad moves the pointer with [remote input](remote.md) messages, behind the same
    `remote_input` toggle, so it needs no capability of its own. A PC that gets a press for it anyway runs nothing
    and answers `INTERNAL`. It can't be a macro step or a side of a toggle. A phone that doesn't know the kind drops the tile.
  - Parameterized on the PC (parameters stay on the PC and are never sent over the wire):
    - `"shortcut"` (custom keyboard shortcut: key + modifiers)
    - `"open_url"` (`http` or `https` URL)
    - `"type_text"` (text snippet typed into the focused field)
    - `"launch_app"` (`.exe` or `.lnk` picked on the PC, launched via `ShellExecuteW` without arguments)
    - `"run_command"` (command written on the PC; requires the per-device `commands` toggle)
    - An app group (#1085): opens a group of a phone's apps in windows on the PC. It goes to phones as `"launch_app"`, which every version knows, with the name the user gave it. Which phone and which apps stay on the PC.
    - `"macro"` (1..=16 steps run in order, each one of the kinds above except `"macro"`, with a pause of up to 10 s after it and 30 s in all; the PC answers the press at once and runs the steps after; `needs_commands` when a step runs a command)
    - `"toggle"` (on and off in turn, #640: one action turns it on, another turns it off, each one of the parameterized or plain kinds above except `"macro"`; a press runs the side for the tile's state and, when that ran, turns the tile over. The PC keeps which toggles are on across restarts and reports them in `deck.state` `toggles_on`, so a phone shows the tile lit while it's on; `needs_commands` when a side runs a command. A phone that doesn't know the kind drops the tile.)
  - Power: `"restart_pc"`, `"shut_down_pc"`. A phone asks the user before it sends the press. Neither can be a macro step or a side of a toggle.
- **Icons (`icon`):** `"play"`, `"pause"`, `"skip_next"`, `"skip_previous"`, `"volume_up"`, `"volume_down"`, `"volume_off"`, `"mic"`, `"mic_off"`, `"lock"`, `"desktop"`, `"switch_window"`, `"screenshot"`, `"shortcut"`, `"globe"`, `"text"`, `"app"`, `"terminal"`, `"sparkle"`, `"star"`, `"power"`, `"restart"`, `"bolt"`, `"toggle"`, `"zoom_in"`, `"zoom_out"`, `"magnifier_off"`, `"touchpad"`.
- **Colors (`color`):** `"amber"`, `"coral"`, `"red"`, `"teal"`, `"green"`, `"blue"`, `"violet"`, `"slate"`.

### 2.6 `pc.radio.set`

Sent by a phone to a PC that offers `pc.radios` to turn its Wi-Fi and/or
Bluetooth on or off (#636). Same permission as `pc.audio.set`: `pc_actions`
or `remote_input` on for that phone, else `DENIED`.

```
PcRadioSet = {
  wifi?:      bool,   // at least one of the two
  bluetooth?: bool,
}
```

The PC answers `ok` once the switch is made and sends `deck.state` with the
new values; `INTERNAL` when the system refused (Windows' radio access, or
NetworkManager's or BlueZ's policy on Linux). A phone asks before turning the
PC's Wi-Fi off, since it may be how it reaches that PC.

### 2.7 `deck.image`

A tile can show a picture the user chose on the PC instead of its icon
(#490). The layout names it by ID, and a phone asks for each picture it
doesn't have:

```
DeckImageGet = {
  id: text,                 // 32 lowercase hex digits
}

DeckImage = {               // the answer, t = "deck.image.data"
  id:  text,
  png: bytes,               // a PNG, at most 64 KiB and 256 x 256 pixels
}
```

A picture's ID is the first 16 bytes of the SHA-256 of its PNG, in lowercase
hex, so the same picture keeps its ID and a phone can keep it as long as a
tile names it. A phone checks that the PNG it gets hashes to the ID it asked
for and fits the limits; otherwise the tile keeps its icon. It drops the
pictures the PC's newest layout no longer names.

The PC answers only a phone it sends its layout to: `DENIED` when both
`remote_input` and `pc_actions` are off for it, `NOT_FOUND` for an ID it
doesn't have, `UNSUPPORTED` when it doesn't offer `deck.actions`, and
`BAD_MESSAGE` for an ID that isn't 32 hex digits. A PC that doesn't know
pictures never names one, and a phone that doesn't know them ignores the field
and shows the icon.

### 2.8 `pc.outputs.watch`, `pc.outputs` and `pc.output.set`

The PC's audio outputs, each with a volume of its own (#1731), between a phone
and a PC that offers `pc.audio.outputs`. A PC that doesn't offer it, and a
phone that doesn't know it, keep the one volume of `deck.state` and
`pc.audio.set`.

```
PcOutputsWatch = {
  on: bool,                 // the phone's user looks at the list, or closed it
}

PcOutputs = {
  outputs: [PcOutput],      // 0..=32, by name
}

PcOutput = {
  id:          text,        // 1..=256 UTF-8 bytes, no control chars; only means something to this PC
  name:        text,        // 1..=128 UTF-8 bytes
  is_default?: bool,        // the PC's default output; left out when false
  volume?:     uint,        // 0..=100; left out when it can't be set (many HDMI displays on a Mac)
  muted?:      bool,        // left out when it can't be muted
}

PcOutputSet = {
  id:      text,            // one of PcOutputs' IDs
  volume?: uint,            // 0..=100; at least one of the two
  muted?:  bool,
}
```

A phone sends `pc.outputs.watch { on: true }` when its user opens the list. The
PC answers `ok`, sends `pc.outputs`, and sends it again when an output comes or
goes, another becomes the default, or a volume or mute changes, on the PC or
from a phone. It leaves a list out that says the same as the last one, and
keeps at least 100 ms between two. `on: false`, or the end of the session,
stops it, also when a new session takes its place at once, so a phone asks again
in each new session while the list is open. While the permission is turned off
the PC sends nothing, and goes on when it's back on. While no phone looks that
may, a PC neither reads nor sends the volumes of its outputs.

The list holds the outputs that can play now: not the ones that are unplugged
or turned off, and not the phone itself (`nectarlink:phone_speaker` in
`deck.state`). The IDs are those of `DeckState.output_devices`, so
`pc.audio.set { output }` makes one the default.

`pc.output.set` changes that output only, the default one or not. The PC
answers `ok` once it's set. A phone sends the steps of a slider that's dragged
one after the other, each once the PC answered the one before, and leaves out
those that a newer one has overtaken.

The PC checks the ID against the outputs it has now, and never uses one that
isn't among them. Permission: that of `pc.audio.set`, `pc_actions` or
`remote_input` on for that phone. Turned off while the list is open, no more
lists come.

Errors:
- `BAD_MESSAGE` when neither `volume` nor `muted` is there, `volume` is over 100, or `id` is invalid.
- `UNSUPPORTED` when the PC doesn't offer `pc.audio.outputs`.
- `DENIED` when both `pc_actions` and `remote_input` are off for the phone (closing the list is always allowed).
- `NOT_FOUND` when the PC has no such output now.
- `INTERNAL` when the system refused the change.

### 2.9 `pc.backlights.watch`, `pc.backlights` and `pc.backlight.set`

The brightness of the PC's screens, between a phone and a PC that offers
`pc.brightness`.

```
PcBacklightsWatch = {
  on: bool,                 // the phone shows the sliders, or doesn't any more
}

PcBacklights = {
  backlights: [PcBacklight],  // 0..=16, a laptop's own screen first
}

PcBacklight = {
  id:         text,         // 1..=256 UTF-8 bytes, no control chars; only means something to this PC
  name?:      text,         // 1..=128 UTF-8 bytes; left out when the PC doesn't know it
  built_in?:  bool,         // the laptop's own screen; left out when false
  brightness: uint,         // 0..=100
}

PcBacklightSet = {
  id:         text,         // one of PcBacklights' IDs
  brightness: uint,         // 0..=100
}
```

The list holds only the screens whose brightness the PC can set now. A PC that
offers `pc.brightness` can have none, such as a desktop PC whose monitor
doesn't take it: the list is then empty, and the phone shows no slider.

`pc.backlights.watch` works as `pc.outputs.watch` does (§2.8): the list comes at
once and after each change, at least 100 ms apart, until the phone closes it or
the session ends. A PC that isn't told of changes looks for them every 2 s
while a phone looks. It may keep what an external monitor said for 30 s.

`pc.backlight.set` changes that screen only. A phone sends the steps of a slider
that's dragged as it does an output's volume: each once the PC answered the one
before, leaving out those that a newer one has overtaken.

- Windows sets a laptop's own screen through WMI (`WmiSetBrightness`) and
  external monitors through DDC/CI. Two external monitors that show the same
  picture aren't listed: Windows doesn't say which answers for which.
- Linux sets the kernel's backlights through logind. 0 % is the lowest level,
  and for a backlight of the type `raw` 1 % of its highest: lower ones are often black. External monitors are
  among them only with the ddcci kernel driver.
- macOS doesn't offer it.

Permission: that of `pc.outputs.watch` and `pc.output.set`, so `pc_actions` or
`remote_input`. NectarLink on a phone asks for more: it shows the sliders only
with `pc_actions` on (`device.pc_brightness`), where the other items of its
**System and power** card are too.

Errors:
- `BAD_MESSAGE` when `brightness` is over 100, or `id` is invalid.
- `UNSUPPORTED` when the PC doesn't offer `pc.brightness`.
- `DENIED` when both `pc_actions` and `remote_input` are off for the phone (closing the list is always allowed).
- `NOT_FOUND` when the PC has no such screen now.
- `INTERNAL` when the system or the monitor refused the change.
