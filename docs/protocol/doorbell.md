# Doorbell

iOS stops NectarLink soon after it leaves the screen, so something sent to a
sleeping iPhone waits until its user opens the app. The doorbell is how a PC
wakes the app over Bluetooth Low Energy instead: iOS starts it for a few
seconds, it connects as it always does, and takes what waits.

It's off until the user sets it up, for one iPhone and one PC that are paired
already. **Nothing the user sends crosses Bluetooth**: a ring says "connect to
me" and nothing else.

A PC that can offers `doorbell` in its hello. Whether its Bluetooth is there
and on, it says when it's asked.

## Setting it up

Over the session, on the iPhone's word:

```
t = "doorbell.setup"                        iPhone → PC, answered with
t = "doorbell.offer"   b = { key: bytes }   32 random bytes
```

The PC answers `busy` while its Bluetooth is off and `unsupported` when it has
none that can do this. With its answer the PC can be found over Bluetooth for
three minutes, by the service below. After that an iPhone that was there before
still connects, by the address it knows, and nobody should find the PC by the
service. Linux leaves the ID out of the advertisement then. Windows is told that
the PC isn't to be found, and Microsoft names the ID only for one that is. macOS
has one way of advertising: there the ID is always in it.

The PC uses the key once it hears something made with it. Until then a key
from before still counts, so a setup that isn't finished breaks nothing.

Any device can advertise the service's ID and take a hello. So once the PC hears
a new key it rings at once, and for three minutes it answers every hello with a
ring. Only a PC with the key can make one. The iPhone counts the setup as done
when such a ring checked out, and not because its hello was taken. The ring can
arrive before the answer to the write. Without one it says hello again every 5
seconds, three times in all, and then gives up. A setup that came to nothing
after the PC gave a key ends with `doorbell.forget`, so the PC doesn't wait to
be found for the rest of the three minutes.

`doorbell.forget` (either way, no body) ends it. Both sides delete the key. A
device that's away hears it when it next connects. Unpairing ends it too.

A phone takes `doorbell.*` from a PC only, and a PC from a phone only.

## Over Bluetooth

The PC has one service, and the iPhone connects to it. The IDs are the same on
every PC.

| | UUID | |
|---|---|---|
| Service | `897a1ec5-cd77-489f-bd2e-103751a0e779` | |
| Ring | `8785472e-418d-4a40-9b58-fb6b884b0af1` | notify, PC → iPhone |
| Hello | `345adffc-753d-4349-9086-27e32313c8e3` | write, iPhone → PC |

Both need an encrypted link, so the two are bonded. For that both show a number
to compare; on Linux, where NectarLink asks, a device that shows none is
refused. A PC that doesn't know a
hello answers the write with the error `0x80` (some versions of BlueZ turn that
into another one).

After each connection the iPhone turns notifications on for Ring, then writes
Hello. That's how the PC knows which of its paired iPhones this is: iOS changes
the address it shows.

Ring and Hello look the same, 16 bytes:

| Bytes | |
|---|---|
| 0-7 | a counter, little-endian |
| 8-15 | the first 8 bytes of a keyed BLAKE3 hash with the doorbell's key, over the words `nectarlink-doorbell-v1` (Ring) or `nectarlink-doorbell-hello-v1` (Hello) and then the counter |

Each side sends its own counter: the time in Unix milliseconds, or one more
than its last one if that's more. The receiver takes nothing whose counter
isn't above the last one it took. So a ring that was recorded can't be played
again, and nobody else can make one. The most a stranger could do is keep the
Bluetooth busy.

## When the PC rings

By itself, when something is queued for an iPhone that isn't connected, or a note is
written in the chat with it ([chat.md §3](chat.md#3-messages)):

- at once, but not within 30 seconds of the last ring or of the iPhone's last
  session;
- again after 1, 5 and 15 minutes and then every hour, while something still
  waits and the iPhone didn't come;
- when the iPhone comes back into Bluetooth reach: at once if the last ring
  reached nobody, else 30 seconds after it.

What a woken iPhone leaves behind, because it's too big for a few seconds, is
rung for once an hour. It isn't rung while it's told to stay disconnected.

A note counts from when it was written, so changing or deleting one that waits
rings for nothing, and several in a row ring once. It's rung for as long as a
link is, two weeks. After that it still waits, and goes with the next visit or
session. The ring for it is the same as any other: it says nothing of a note.

When the user asks for it, at once.

## The visit (`nectarlink-visit/0`)

iOS gives a woken app about ten seconds. That's too short to connect as an open
app does, with everything two devices tell each other then. So it only comes
by. It connects to the PC with this ALPN and its own key, opens one stream, in
the framing of the control stream ([v0 §3](v0.md#3-framing)), and asks:

```
t = "doorbell.visit"     id = n   b = { notes?: bool }
t = "doorbell.enough"    id = n   (no body)
t = "doorbell.waiting"   re = n   b = { coming: uint, files: uint, bytes: uint,
                                        names?: [text], ring?: bool, unlock?: bool }
```

`notes` says that the iPhone takes the chat's notes in a visit. Without it, or
without a body, the PC sends none, and they wait for a session.

| Field | |
|---|---|
| `coming` | How many texts, links, notes and small files the PC hands over now |
| `files`, `bytes`, `names` | Files that go on waiting because they're too big, their size together, and the names of the first three at most |
| `ring` | The PC's user looks for the iPhone |
| `unlock` | The PC's lock screen waits for the iPhone |

Then the PC sends what waits. The chat's notes go first, as in a session
([chat.md §3](chat.md#3-messages)): `chat.message` one after another, each after the
answer to the one before, with the `chat.edit` and `chat.delete` that belong to
them. Then the rest, oldest first, each as in a session: `clip.set`,
`link.open`, `task.notify`, a picture for the clipboard, or a file transfer. One
visit takes 2 MB, notes included; what doesn't fit is counted in `files` and holds up nothing
smaller behind it. When everything was handed over the PC sends a `ping`, and
closes the connection with the reason `visited` once that's answered. What wasn't finished goes on waiting.

A visit is no session. The PC goes on showing the iPhone as asleep, no greeting
is exchanged, and nothing happens that happens when a device connects or
leaves.

When the app is opened meanwhile, or its time is up, the iPhone sends
`doorbell.enough` before it closes the connection. The PC hands over nothing
more and answers `ok` once every text, link and note it sent was answered. So none is
cut off without the PC knowing whether it arrived. When iOS ends the app before
that, a note goes on waiting and is sent again under the same ID, and the iPhone
shows it once. A file is, and goes on from
there later. The session does the rest.

The PC takes a visit only

- from the key of a paired device, and closes any other with `UNPAIRED` before
  anything else is done for it;
- from one whose doorbell is set up, and closes any other with `DENIED`;
- while it takes sessions from it, over the networks it takes them over;
- one at a time, six in a minute, and for 20 seconds at most.

A transfer that's more than 2 MB after all the iPhone refuses with
`DOORBELL_LATER`. It goes on waiting for the app to be opened, as if it hadn't
been offered.

In a visit a PC takes `doorbell.visit`, once, and `doorbell.enough`, and nothing else: no other message, no
stream and no datagram. The iPhone takes what's listed above. What it doesn't
take is refused with `UNSUPPORTED`. The switches decide as in a session, and the
doorbell, the pairing and the network are looked at again before each thing
that's handed over.
