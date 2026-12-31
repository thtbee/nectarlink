# Proximity service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md) and the beacon in
> [actions §2.3a](actions.md#23a-pcbeacon_key-bluetooth-beacon); breaking
> changes are allowed until v1. License: CC BY 4.0.

A phone can limit what a PC gets from it while the phone is away from that
PC: its notifications, trusted actions (mirroring, control and the like) and
automatic clipboard sync. The phone measures and the phone enforces. The PC
broadcasts its beacon, follows what the phone says, and runs its own
"When phone moves away" and "When phone comes back" rules on it.

Proximity guards against casual access and a screen left unattended. It
doesn't stop a targeted radio attacker: a live Bluetooth relay next to the
phone makes it think it's near, and nothing at the Bluetooth LE level can
tell without distance bounding, which desktop PCs don't have.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `proximity` | both | Understands `proximity.state`, `proximity.watch` and `pc.beacon_state` |
| `beacon.proximity` | phone | Judges nearness by its PC's beacon (§4) |
| `beacon.uuid` | phone | Recognises the beacon as a rotating service UUID (§5) |
| `beacon.uuid` | PC | Broadcasts its beacon in that form (macOS) |
| `proximity.ask` | phone | Offers its settings for a PC on `proximity.ask` |

Senders check the other device's capabilities first. Older peers announce
none of these, ignore the messages, and get nothing new.

## 2. Messages

All one way, on the control stream (no `id`, no reply).

```
t = "proximity.state"   b = { state: text, reason?: text, level: text,
                              gates: { notify?: bool, control?: bool, clipboard?: bool },
                              rssi_dbm?: int }
t = "proximity.watch"   b = { walk_away?: bool, calibrate?: bool }
t = "pc.beacon_state"   b = { state: text }
t = "proximity.ask"     b = { }
```

Every word is a short lowercase token (`a-z` and `_`, 1 to 24 characters).
Receivers ignore a body with a malformed word, and keep words they don't know
as they are, for newer peers.

### 2.1 `proximity.state` (phone to PC)

The phone's verdict for this PC, sent at session start and on every change.

- `state`: `near`, `away` or `unknown`. Anything but `near`, a word from a
  newer phone included, counts as not near.
- `reason`: why.
  - Near: `usb`, `ble`, `network` or `override` ("I'm at <PC>").
  - Away: `relay`, `not_heard` or `far`.
  - Unknown: `bt_off` (Bluetooth is off on the phone), `no_permission` (the
    phone may not look for nearby devices) or `pc_no_beacon` (the PC said its
    beacon is silent, and nothing was heard lately).
- `level`: how near counts. `room` (in the same room), `network` (on the
  same network) or `desk` (at the desk, measured where the user sits).
- `gates`: what the phone limits while not near. Missing ones are off.
  - `notify`: "Hide notifications while I'm away".
  - `control`: "Mirroring and control only while I'm near".
  - `clipboard`: "Clipboard sync only while I'm near".
- `rssi_dbm`: the phone's smoothed reading of the beacon, from -127 to 20.
  Sent only while the PC asks with `proximity.watch { calibrate }`; never
  otherwise.

The phone listens for the beacon only while a gate is on or the PC's last
`proximity.watch` asks; otherwise the verdict carries its gates for the PC
to show.

### 2.2 `proximity.watch` (PC to phone)

What the PC wants judged even with every gate off, sent at session start
when anything is asked and on every change.

- `walk_away`: the PC has an enabled "When phone moves away" or "When phone
  comes back" rule.
- `calibrate`: the PC's Settings show this phone's reading now.

### 2.3 `pc.beacon_state` (PC to phone)

Whether the PC can broadcast its beacon, sent at session start and on every
change. It's a message rather than a capability because Bluetooth is turned
on and off mid-session.

| `state` | Meaning |
|---|---|
| `ready` | It can broadcast; nobody has asked yet |
| `broadcasting` | On the air |
| `no_adapter` | No Bluetooth adapter (or no Bluetooth service on Linux) |
| `bt_off` | Bluetooth is turned off |
| `cant_advertise` | The adapter can't advertise, or its last broadcast failed or was stopped, until one works again |

A phone treats `no_adapter`, `bt_off` and `cant_advertise` as "the PC can't
be heard" (`unknown` with `pc_no_beacon`, unless it heard the beacon lately)
and offers only the network level for a PC that has no adapter.

### 2.4 `proximity.ask` (PC to phone)

The user asked on the PC to change the phone's limits for it ("Ask on
phone"), since only the phone can. The phone offers its settings for that
PC, as a notification. Sent only to a phone offering `proximity.ask`.

## 3. Judging (informative)

The phone keeps one verdict per PC it judges.

- **USB** counts as near. A **relay** path (or no path picked) that lasts
  10 seconds counts as away, and clears the readings and the override.
  Shorter, as in a Wi-Fi roam, the verdict stays what it was. **Network** level: near on a local
  path.
- **Bluetooth** levels use the median of the readings of the last 15
  seconds (at most 5).
  - Near once 2 of the last 3 readings are at the level's enter threshold or
    stronger, or 1 reading is 6 dB stronger.
  - Once near, away only after the signal stays under the leave threshold
    (10 dB under enter) or isn't heard for 30 seconds. Readings in between
    never flap.
  - "In the same room" enters at -80 dBm. "At the desk" enters at the median
    measured where the user sits less 6 dB, kept between -85 and -55 dBm.
- **Override** ("I'm at <PC>") counts as near for an hour. It ends early on
  a relay path or a disconnect, or when a new near reading is followed by
  away, but not on weak readings that were already there when it was set.

The numbers are starting points and may change between versions; peers
don't depend on them.

## 4. The beacon for proximity

The beacon is the one in [actions §2.3a](actions.md#23a-pcbeacon_key-bluetooth-beacon).
Besides the cases there, a PC broadcasts while a phone offering
`beacon.proximity` is connected over a direct local path (not USB, not a
relay) and either:

- that phone's last `proximity.state` has a Bluetooth level (`room` or
  `desk`) with a gate on, or
- the PC asks it to judge (`proximity.watch`).

So a PC on a network with no such phone, a cafe say, doesn't broadcast for
proximity. The phone listens only while it judges a PC that's on a local
path, never on USB.

## 5. The UUID form (macOS)

macOS doesn't let an app put manufacturer data in an advert, so a Mac
broadcasts the beacon as a 128-bit service UUID instead:
`BLAKE3-keyed(key, "nectarlink-beacon-uuid-v2" || u64_le(window))[0..16]`,
with the UUIDv4 version (`0100` in the top bits of byte 6) and variant
(`10` in the top bits of byte 8) set. `key` and `window` are those of §2.3a.
A phone matches the exact UUIDs of the window before, the current window and
the next one, so the form has no fixed part that identifies the app.

A PC offering `beacon.uuid` broadcasts only this form, and only for phones
that offer `beacon.uuid`. That also brings "Wake when PC is nearby" to Macs.

## 6. What the phone limits

### 6.1 Notifications

While `gates.notify` is on and the phone isn't near, the phone holds this
PC's notifications as it does for `notify.hold` ([notifications](notifications.md)).
The two holds compose: the phone sends nothing while either one is on. When
both end, it sends one `notify.snapshot`, which never alerts. No new message
is needed, so a PC that doesn't know proximity still gets notifications by
the phone's hold.

New texts, calls and photos go by the same hold, from the moment the phone
stopped being near (kept across sessions and restarts):

- no `sms.changed`, `call.log.changed`, `photos.new` or `photos.changed`, and
  a `call.state` only when a call ends, without who it was;
- `sms.threads` and `sms.messages` leave out texts that came in since, and
  `call.log` and `photos.list` start before that moment;
- `backup.list` and `backup.part` get `PHONE_AWAY`.

When the hold ends, the phone sends `sms.changed` with no thread,
`call.log.changed`, `photos.changed` and the current `call.state`.

### 6.2 Trusted actions

While `gates.control` is on and the phone isn't near, the phone refuses
these requests from that PC with `error { code: "PHONE_AWAY" }`:

- `mirror.start` for its screen, an app window or its sound;
- input on a mirror (`mirror.input`, pointer and keys);
- the phone's camera and microphone;
- browsing its storage;
- reading its photos, and deleting them;
- sending or deleting texts, and placing calls;
- changing its quick settings, except the PC's own activity hint.

`device.ring` ("Find phone") always works.

While the phone can't tell (`unknown`), it asks its user "Allow once?"
before refusing. Listing photos (`photos.albums`, `photos.list`,
`photos.thumbs`) is refused without asking, as PCs do it on their own. An answer allows that request, and the sessions it starts
keep going until the verdict changes. A question stays open when the
connection ends: what the PC asks over the next one waits for the same answer.

When the phone moves away, it ends what's running. For a mirror session it
sends `mirror.notice { session, code: "phone_away" }`, then `mirror.stop`
without a `reason` (today's PCs show a `reason` as it is). PCs that know the
code show their own words; others ignore it. While the phone can't tell for
30 seconds, it ends them the same way, unless "Allow once" was given.

### 6.3 Clipboard

While `gates.clipboard` is on and the phone isn't near, automatic clipboard
sync pauses both ways: the phone doesn't send its changes, and the PC doesn't
send its copies. Sending a copy by hand still works.

## 7. Moves (PC side)

A PC runs its "When phone moves away" rules when a phone's verdict goes from
`near` to `away`, and its "When phone comes back" rules when it goes from
`away`, after at least 30 seconds, to `near`. Never through `unknown` and
never on the override. "Lock this PC" never runs within 10 seconds of
keyboard or mouse use on the PC.

## 8. Privacy

- The phone broadcasts nothing; the PC broadcasts only as §4 says. The tag
  can't be linked across windows.
- Readings stay on the phone. `rssi_dbm` goes to the PC only while the PC
  calibrates.
- Implementations **MUST NOT** log keys, Bluetooth addresses, readings or
  other people's devices. Logs hold transitions and reasons.
