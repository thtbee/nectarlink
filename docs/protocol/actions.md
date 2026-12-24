# Actions service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

One-shot requests from one paired device to another: a phone locks its PC,
puts it to sleep, or wakes it over the local network with Wake-on-LAN, and
either device opens a web link on the other.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `pc.power` | PC | Locks or sleeps when a paired phone asks |
| `pc.power.hibernate` | PC | Can also hibernate now (`pc.power` with `hibernate`) |
| `pc.power.shutdown` | PC | Can be shut down (`pc.power` with `shutdown`) |
| `pc.power.restart` | PC | Can be restarted (`pc.power` with `restart`) |
| `pc.power.screen-off` | PC | Can turn its screens off and leave the rest running (`pc.power` with `screen_off`) |
| `pc.wake` | PC | Shares its network adapter MAC and subnet broadcast addresses (`pc.wake_info`) so a paired phone can wake it |
| `link.open` | both | Opens web links a paired device sends |
| `task.notify` | both | Sends or shows watched PC task notifications (`task.notify`) |
| `beacon.rotating` | phone | Takes the PC's beacon secret (`pc.beacon_key`) and recognises its rotating Bluetooth beacon |
| `beacon.wake` | phone | Wants the PC's Bluetooth beacon ("Wake when PC is nearby" is set up, or for a few minutes while it's being set up) |
| `beacon.proximity` | phone | Judges whether it's near the PC by the beacon ([proximity](proximity.md)) |
| `beacon.uuid` | both | The beacon as a rotating service UUID (§2.3a) |

Senders check the other device's capabilities first and don't send a
request it doesn't offer.

## 2. Messages

All on the control stream. `pc.power`, `link.open` and `task.notify` are
requests answered with `ok` or `error`; `pc.wake_info` and `pc.beacon_key`
are one-way events (no `id`, no reply).

```
t = "pc.power"           id = n   b = { action: "lock" | "sleep" | "hibernate" | "shutdown" | "restart" | "screen_off" }
t = "link.open"          id = n   b = { url: text, title?: text }
t = "task.notify"        id = n   b = { id: text, title: text, active: bool, elapsed_ms: uint, exit_code?: int }
t = "wake.relay"         id = n   b = { mac: bytes(6), broadcast?: text }
t = "elevated.usb.start" id = n   b = { apk: text, token: text, grants?: [text] }
t = "elevated.usb.ready" re = n   b = { port: uint }
t = "adb.prove"          id = n   b = { nonce: text }
t = "ok"                 re = n
t = "pc.wake_info"                b = { macs: [text, ...], broadcasts?: [text, ...] }
t = "pc.beacon_key"               b = { key: text }
```

### 2.1 `pc.power`

Asks the PC to lock (show the sign-in screen), to sleep, or to hibernate. For
`lock` the PC answers once it has locked, or `INTERNAL` when it couldn't (an
older PC answers `ok` before it tries). For the others it answers `ok` before
it acts, and waits a moment before sleeping or hibernating so the answer
leaves before its network goes down.

`shutdown` goes only to a PC offering `pc.power.shutdown`. It shuts down the
normal way: an app with unsaved work can still stop it, and nothing is forced.

`restart` goes only to a PC offering `pc.power.restart` (Windows and Linux)
and uses the same confirmation and normal app-closing behavior as shutting
down.

`screen_off` goes only to a PC offering `pc.power.screen-off`. It turns the
PC's screens off and nothing else: apps keep running, the session stays
unlocked, and the mouse or keyboard turns the screens back on. Like `lock`,
the PC answers once it has done it, or `INTERNAL` when it couldn't. A PC
offers it only where turning the screen off doesn't also sleep the PC:
Windows without Modern Standby, macOS (`pmset displaysleepnow`), and Linux
sessions it knows how to blank (X11, GNOME, KDE Plasma on Wayland, niri).

`hibernate` goes only to a PC offering `pc.power.hibernate`, which it does
only while hibernation works there: Windows can have it turned off
(`powercfg /h off`), and Linux needs logind to say `CanHibernate` is `yes`.

Errors: `DENIED` when the user turned PC actions off for the phone (the
`pc_actions` device toggle, on by default); `UNSUPPORTED` when the device
doesn't do this, or for an action it doesn't know.

Shutting down and restarting are easy to set off by accident and lose unsaved
work: an app **SHOULD** ask its user before it sends either.

### 2.2 `link.open`

Asks the receiver to open `url`, which **MUST** be an `http`, `https` or
`geo:` link of at most 4,096 bytes with no whitespace or control characters.
Receivers **MUST** check this themselves and answer `BAD_MESSAGE` to
anything else; no other kind of link is ever opened. An optional `title`
(e.g. the currently playing video's title) may accompany video handoff URLs so
both devices can record a friendly title alongside the timestamp and raw URL in
the timeline.

Map handoff uses either `geo:<lat>,<lon>?q=...` URIs or web map URLs (Google
Maps, Apple Maps, Bing Maps, OpenStreetMap). Video handoff preserves or
attaches the playback timestamp in the URL (`?t=<seconds>` / `&t=<seconds>s` on
YouTube, `#t=<seconds>s` on Vimeo, `?t=<seconds>` on Twitch).

A PC opens `http`/`https` links in its default browser and converts `geo:`
URIs to an HTTPS map search URL. When the Android app is in the foreground, it
opens the link or map intent immediately (`ACTION_VIEW`, falling back to an
HTTPS map URL if no Maps app handles `geo:`); when in the background, it posts
a high-priority notification (`Open`, `Open in Maps`, or `Continue watching`)
the user taps to open it. `INTERNAL` means it couldn't be opened or shown.
`DENIED` means the receiver's user turned links off for the sender (the
`links` device toggle, on by default).

Links open at most once. When the peer is offline, or the session ends before
the `link.open` request is written, the link waits in the send queue and opens
once on reconnect. Once a `link.open` request has gone out on the wire, a lost
answer fails the call (or marks a queued link failed, without retrying)
instead of sending it a second time. "Written" means the control stream's
writer took the request: one still in the session's outbox when the session
ends never goes out.

### 2.3 `pc.wake_info` (Wake-on-LAN)

Sent by a PC to a paired phone on session startup and whenever the PC's
network adapters or IPv4 addresses change:

- `macs`: up to 8 6-byte hardware addresses of the PC's physical Ethernet
  and Wi-Fi adapters that are currently up, formatted as lowercase
  `"aa:bb:cc:dd:ee:ff"`, with wired Ethernet listed first. All-zero
  (`00:00:00:00:00:00`) and broadcast (`ff:ff:ff:ff:ff:ff`) addresses are
  invalid.
- `broadcasts` *(optional)*: up to 16 directed IPv4 subnet broadcast
  addresses (e.g. `"192.168.1.255"`) computed from those adapters' current
  IPv4 addresses and prefix lengths (`ip | !mask` for prefix lengths
  `1..=30`).

When the user turns the `pc_actions` device toggle off for a phone, the PC
sends `pc.wake_info` with an empty `macs` list so the phone clears any
stored wake info for that PC.

The phone persists the latest `pc.wake_info` per PC in its store so it
survives restarts. To wake an offline PC, the phone sends the standard
102-byte Wake-on-LAN magic packet (`6 × 0xFF` followed by the 6-byte MAC
repeated 16 times) over UDP to ports `9` and `7`, addressed to each stored
subnet broadcast address, to the PC's last IPv4 addresses on its LAN and to
`255.255.255.255`, repeated a few times over ~2 seconds. The unicast copy
reaches a sleeping PC where a router or mesh system drops broadcasts; only
addresses the phone counts as the PC's LAN are used (private and tailnet
ranges, or a network the phone is on), never a public or NAT address seen
away from home. On Android each packet also goes out on the phone's Wi-Fi
or Ethernet network, so a VPN or mobile data as the default network doesn't
carry it away from the LAN. When not one packet could be sent, the phone
reports an error instead of waiting for the PC. When the phone is away from the LAN, it can also ask another
online device on the PC's network to broadcast the magic packet on its
behalf via `wake.relay { mac, broadcast? }`; the relay only honours `mac`
and `broadcast` values that match a paired PC's stored `pc.wake_info`.

### 2.3a `pc.beacon_key` (Bluetooth beacon)

A PC may broadcast a Bluetooth LE beacon so a paired phone set to "Wake when
PC is nearby" wakes when it's in range. Its manufacturer data (company
`0xFFFF`) is 13 bytes: `NCTR\x02`, then the first 8 bytes of
`BLAKE3-keyed(key, "nectarlink-beacon-v2" || u64_le(window))`, where `window`
is Unix time divided by 900 (15 minutes) and `key` is a random 32-byte secret
the PC keeps.

The PC sends `key` (64 lowercase hex characters) to each phone offering
`beacon.rotating`, at session start and whenever it makes a new key, which it
does when a paired device is removed. The phone keeps it with that PC and
forgets it on unpairing. To recognise its PC, a phone looks for the frames of
the window before, the current window and the next one.

The PC broadcasts only while a paired phone offers `beacon.wake`, or a paired
phone doesn't offer `beacon.rotating` (an older app, which may still rely on
the beacon; this second case is for one release), or a connected phone judges
whether it's near by it ([proximity](proximity.md) §4). Earlier PCs broadcast
`NCTR\x01` and the first 8 bytes of their device ID; phones still look for
that from a PC that never sent `pc.beacon_key`, also for one release.

A PC that can't put manufacturer data in an advert (macOS) offers
`beacon.uuid` and broadcasts the beacon as a 128-bit service UUID instead,
for phones that offer `beacon.uuid` too ([proximity](proximity.md) §5).

### 2.4 `task.notify` ("Ping me when it's done")

Sent by a PC (`nectarlink notify-when <pid | -- command...>`) to report a
watched process or command to a paired phone:

- `id`: stable identifier for the task (`1..=64` bytes of `A-Z`, `a-z`, `0-9`, `_`, `-`, `.` and `:`).
- `title`: human-readable task name (`1..=120` characters, e.g. `"cargo test"`).
- `active`: `true` while the command is running; `false` when it has finished
  or been cancelled.
- `elapsed_ms`: milliseconds the command has been running (when `active` is
  `true`, used by the phone to anchor its chronometer at `now - elapsed_ms`
  and re-sent on reconnect) or total duration (when `active` is `false`).
- `exit_code`: omitted while `active` is `true`; `Some(code)` when the command
  finished (`0` for success, non-zero for failure); `None` with `active = false`
  when watching was cancelled (dismisses the ongoing notification on the phone).

While `active` is `true`, the phone posts an ongoing, silent chronometer
notification (promoted to an Android 16+ Live Update with
`setRequestPromotedOngoing(true)` and `setShortCriticalText`). When `active`
becomes `false` with an `exit_code`, the phone replaces that notification in
place with a high-importance completion alert (`"<title> finished"` or
`"<title> failed (exit <code>)"`, body `"Took 4m 12s · <PC name>"`).

### 2.5 `elevated.usb` (USB Elevated helper launch)

A phone connected to a paired PC over USB adb (or verified wireless adb) can
ask the PC to apply Elevated permission grants and launch the Elevated helper
using capability `elevated.usb` and messages `elevated.usb.start` /
`elevated.usb.ready`.

See the canonical specification in [`elevated-usb.md`](elevated-usb.md) for the
exact message bodies, allowlisted grants, helper launch command, readiness
handshake, and lifetime rules.

### 2.6 `adb.prove` (a PC shows its debugging access)

A phone asks a PC offering `adb.proof` to hand a one-time code back through
the phone's own shell. The specification is [`elevated-usb.md`](elevated-usb.md) §4.

## 3. Rules

- Implementations **MUST NOT** log links, task titles, or hardware/IP
  addresses in `pc.wake_info` debug output (v0 §11).
- Implementations **MUST NOT** log the beacon key.


