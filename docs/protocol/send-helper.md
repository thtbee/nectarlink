# Sending from an iPhone's share sheet (draft)

> Status: **draft**, not offered by any release yet. Builds on [protocol v0](v0.md)
> and [files](files.md). License: CC BY 4.0.

On an iPhone the share sheet is a process of its own. It can't use the app's
key (a second session with it would replace the app's) and it runs while the
app doesn't. So the app gives its PC a second key, for the share sheet. With it
the PC lets a connection do one thing: hand over what the user shared, as if
the app had sent it.

## 1. Capability

| Capability | Offered by | Meaning |
|---|---|---|
| `send.helper` | PC | Takes a key for an iPhone's share sheet |

A PC without it takes no key, and the share sheet leaves what's shared to the
app, as before.

## 2. The key

On the control stream of an ordinary session, from a phone or tablet to a PC:

```
t = "send.helper.set"     id = n   b = { key: bytes(32) }
t = "send.helper.clear"   id = n   (no body)
```

The PC answers `ok`, or `DENIED` when it doesn't take that key.

- `key` is the public half of an Ed25519 key, as a Device ID is. The app makes
  one for each PC. The secret half **MUST NOT** leave the iPhone.
- The key belongs to the device whose session it came in. A device has one at
  most: a new one replaces it.
- A PC **MUST** refuse its own ID, the ID of any paired device, and a key that
  another device has.
- The app sends it again at every connection. The PC forgets a key that wasn't
  sent for 30 days.
- It ends with the pairing, on either side, and with `send.helper.clear`. An
  app that takes it back while the PC isn't connected sends the `clear` at the
  next connection, and deletes the secret half at once.

A key that's replaced, cleared, run out or unpaired also ends the connection it
has, with whatever is on its way.

## 3. The connection (`nectarlink-send/0`)

The share sheet connects with this ALPN and its own key. The PC looks for the
key among the share sheets' keys only, so:

- an unknown key is closed with `UNPAIRED` before anything else is done for it;
- a paired device's own key is unknown here;
- a share sheet's key is unknown to `nectarlink/0`, and opens no pairing.

The PC takes the connection only over a network it's on itself or a cable,
never over a relay, the internet or a tailnet, whatever is allowed for
sessions, and looks at that again for each stream. "Stop reconnecting" and "USB only" count as for sessions. A key has
one connection, and a newer one replaces it.

There's no greeting. The PC sends nothing about itself, opens no stream and
sends no datagram. The device doesn't count as connected, awake or seen.

## 4. What it can hand over

Every stream is opened by the share sheet and starts with a stream header
([v0 §4](v0.md#4-streams)). The PC looks the key up again for each. There are
two, and anything else is refused with `UNSUPPORTED`:

| `svc` | `op` | `v` | Then |
|---|---|---|---|
| `files` | `send` | 1 | A transfer as in [files](files.md). `recording`, `open_on_arrival` and `share_on_arrival` are refused |
| `send` | `note` | 0 | `send.note`, then one message: `clip.set` ([clipboard](clipboard.md)) or `link.open` ([actions](actions.md)). The PC answers `ok` or an error on the same stream |

```
t = "send.note"   b = { id: text }
```

`id` is the sender's own ID for that text or link: 1 to 100 of `[A-Za-z0-9_/-]`.

The device's switches on the PC decide as for its app: `files`,
`clipboard_receive` and `links`. So do the size limits, the rules for file
names and the check for free space.

Up to four streams are taken at a time, and ten texts and links a minute.
Beyond that the answer is `BUSY`.

A transfer has the ID the app would give it. What the share sheet didn't finish,
because its system ended it, the app offers again with the same ID in its own
session, from the byte where it stopped. A PC saves a transfer once
([files](files.md)).

The same holds for a text or a link. The app opens a `send.note` stream in its
own session, with the ID the share sheet used. The PC remembers the IDs it took
from a device and answers `ok` to one that comes again, without doing it again.
So a page doesn't open twice when the share sheet ended before it heard the
answer. What the PC refused counts as not taken. The limit of ten a minute is
for the share sheet only.

## 5. Security notes

- Whoever gets the secret half out of an unlocked iPhone can, from the PC's own
  network, put files in its download folder and texts on its clipboard and open
  web pages there, until the key ends. They can't read anything, and can't
  control anything.
- Neither half is written to a log, a report or an error text.
- What came this way is marked `via=share_sheet` in the PC's activity log.
