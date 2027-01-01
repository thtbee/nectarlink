# Bluetooth link

When a phone and a PC reach each other no other way (no shared network, no
mobile data, no cable), the PC can carry the session over a Bluetooth link to
a phone it's bonded with. Nothing new goes over the air: the link carries the
same QUIC session, with the same TLS identities, as the USB tunnel does.

## Who does what

- The phone listens for RFCOMM links on service UUID
  `a3f6b0e2-5c1d-4b7e-9e2a-7d4c1f8b6e53` (secure RFCOMM, so the PC has to be
  bonded in the phone's Bluetooth settings). It pipes each link into a
  loopback TCP port the core opens (`Node::start_bluetooth_listener`).
- The PC connects to that service on phones it's bonded with, only while the
  setting is on and a paired phone is offline (`Node::bluetooth_wanted`), and
  exposes the link on a loopback TCP port it hands to
  `Node::connect_bluetooth`. Windows uses Winsock RFCOMM (`AF_BTH`, the
  service UUID, port 0); Linux registers a BlueZ `Profile1` client for the
  UUID and calls `Device1.ConnectProfile`. It tries as soon as a phone goes
  offline, then waits 3, 5, 10, 20, 30, 60, 120 and then 300 s between tries
  that find no phone, and starts over from the first wait when Bluetooth
  comes back on or the setting is turned on.

## On the link

The same framing as the USB tunnel ([elevated-usb.md](elevated-usb.md) for the
USB side, and [v0.md §9.3](v0.md#93-usb-flow)): an `NLQU` hello each way (magic, `u16` big-endian length, JSON with
`v`, `id`, `name` and `usb_only`, always false here, and no `nonce`), then QUIC datagrams as `u16` big-endian length-prefixed
frames. Each side bridges the frames to a loopback UDP socket for its QUIC
endpoint.

## Rules

- Only devices already paired in NectarLink, with reconnecting on: an
  unpaired peer's hello ends the link, and nothing pairs over it. A Bluetooth
  bond never stands in for NectarLink's pairing.
- A USB tunnel wins: no link is set up beside one, and a cable replaces a link.
- The connection uses any other path it finds (the local network) as soon as
  that works; the session reports `ConnectionPath::Bluetooth` while the link
  is the path in use, and while no path is chosen yet (as the connection
  opens, or after a network change) and the link is one of them.
- While on Bluetooth, only light messages go either way. No data streams, no
  QUIC datagrams, and none of the `mirror.`, `photos.`, `storage.`,
  `webcam.`, `camera.`, `pointer.`, `mic.`, `stream.`, `files.`, `audio.`,
  `elevated.`, `wallpaper.` or `sd.` messages, `media.watch`, `media.file`,
  `call.audio.*` (the sound check's `call.audio.test.*` too) or `sms.part`.
  A request for one is answered with `unsupported` and the link stays up.
- Files, a copied picture and a camera request wait for a network path
  instead, as for a device that's offline.
- A network change on either device doesn't probe a Bluetooth session: the
  link doesn't run over a network, and its round trip can be longer than that
  probe's 2 seconds. The heartbeat watches it (#1220).

## Bluetooth only

Two devices can be set to reach each other over this link and no other way (0.1.9): a phone
and a PC that both announce `link.bluetooth`, which each does while its link is on and its
Bluetooth can be used. It's one setting for the pair, kept by each device for the other.

While it's on for a device, this one:

- **MUST NOT** dial it, or answer its dials, over a network, a relay or a cable, its USB
  tethering included. It closes such a connection with application code 0 and the reason
  `bluetooth only`, before it greets, and a session on another path ends at once. So does a
  session that gets another path beside the link's.
- **MUST NOT** look it up (mDNS, DNS, pkarr), hole punch to it, or tell it its own addresses
  in a connection over the link.
- leaves a USB tunnel to it unused: it answers the hello, and carries nothing.
- sends it no Wake-on-LAN packets.

Pairing is left out of all that: it needs a network or a cable, and ends the setting on both
devices once it's done.

**Agreeing on it.** In `hello.update`, `bluetooth_only` says how it's set on the sender, and
with `changed` that its user changed it there and the receiver hasn't said yet that it knows.
A device sends it as a session starts when it's on or changed, when it changes, and in
answer to one that says `changed`. A receiver that has it set otherwise:

- takes over what was `changed`, unless it has such a change of its own;
- with none or two of them, takes over `on`;
- **MUST NOT** take over `on` but in a session over the link, which shows that it works;
- answers with its own, now the same.

A device whose change comes back the same knows that the other one has it, and stops saying
`changed`. If that turned it off, it closes the session over the link with the reason
`bluetooth only is off`, and the next one looks for every path from the start.

Until the two meet over the link, the setting is only on where it was turned on, so turning
it off there is enough when Bluetooth doesn't work. A device that was turned away with
`bluetooth only` **SHOULD** dial only through the link while there is one, and may show its
user why. A device from before 0.1.9 never announces `link.bluetooth`; one that went back to
such a version is turned away on every other path, and its sessions over the link end as soon
as it moves them.

## An iPhone's notifications

An iPhone shows its notifications to no app, but it does to a computer it's
bonded with over Bluetooth Low Energy, like to a watch or a car. A PC that
offers `bridge.ios` (Windows, Linux) reads them there, with no NectarLink open
on the iPhone. **None of it crosses this protocol**: the iPhone talks to the
PC's Bluetooth, the PC feeds its own app.

| Service | Gives |
|---|---|
| Apple Notification Center Service | notifications, one or two buttons each, incoming and ongoing calls |
| Apple Media Service | what plays, and play, pause, next, previous and volume steps |
| Battery Service (Bluetooth SIG) | the battery level |

It's off until the user sets it up for one iPhone that is already paired with
NectarLink, and says which Bluetooth device that iPhone is. As above, a
Bluetooth bond never stands in for NectarLink's pairing.

**Keys.** The iPhone numbers its notifications anew in every connection, and
first sends what it still shows. The PC makes a key from the app, the date, the
title and the text (`ancs:` and 32 hex digits of a BLAKE3 hash), so the same
notification has the same key every time. What the iPhone sends first replaces
the list and pops nothing up.

**Clearing** a notification presses its second button, which is Clear on nearly
all of them. When it's something else (Decline, Delete), the notification only
goes on the PC. An incoming call is never in the list, since clearing it would
decline it.

### An iPhone's texts

An iPhone also gives a computer what it gives a car, over classic Bluetooth:
its recent texts, its contacts and its recent calls. That has a switch of its
own on the same page, off until it's turned on.

| Service | Gives |
|---|---|
| Message Access Profile (`0x1132`) | the texts in its inbox, with who sent them, and sends new ones |
| Phone Book Access Profile (`0x112F`) | contacts with their numbers, and the last 200 calls |
| Message Notification Service (`0x1133`), on the PC | the iPhone connects to it and says that a text came |

It gives one conversation for each number, no groups, no pictures, and little
from before the two were connected. The PC keeps texts in memory only. Contacts
come this way only while the iPhone's app isn't connected: it has more to say
about them. A text the user reads on the PC counts as read there. The iPhone is
asked to count it as read too, and may not.

### An iPhone's calls

A PC that offers `bridge.ios.calls` (Linux, with PipeWire 1.4 or later) can be
the iPhone's hands-free set (`0x111E`), as a car is. That too has a switch of
its own, off until it's turned on. The iPhone's calls then ring on the PC and
go through its speakers and microphone, and the PC can dial, answer, hang up,
hold and send tones. Mute is the PC's own microphone.

While the iPhone is connected that way, the calls its notifications tell of are
left out, so none shows twice.

**`bridge.state`** (PC to that iPhone; after `hello` and whenever it changes):

```
t = "bridge.state"   b = { ancs: text, ams: text, battery: text, ? map: text, ? pbap: text, ? hfp: text }
```

`map` is its texts, `pbap` its recent calls and contacts, `hfp` its calls
through the PC.

Each is `off` (not set up, and any word a device doesn't know), `setup` (nothing
came yet), `blocked` (the iPhone doesn't allow it, or the bond has to be made
again) or `on`. It stays `on` while the iPhone is out of reach. A phone takes it
from a PC only.
