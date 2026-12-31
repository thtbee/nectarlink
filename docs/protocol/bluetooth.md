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
