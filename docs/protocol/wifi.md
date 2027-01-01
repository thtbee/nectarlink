# One Wi-Fi network for the other device (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A phone and a PC give each other one Wi-Fi network at a time, which its user picked
([#1781](https://github.com/offhive/nectarlink/issues/1781)). The user of the other
device agrees before anything is saved there, and only then does the password leave.

There is no message that asks for, lists or searches another device's networks, and
none may be added: which networks someone saved shows where they have been. Nothing is
synced, queued or sent in the background.

## 1. Capability and switch

| ID | Offered by | Meaning |
|---|---|---|
| `wifi.join` | phone, PC | Shows its user a network the other device sends, and adds it when they agree |

A device offers it even when it can only show the network and copy its password. A server
without a screen never does: nobody is there to agree. An app before 0.1.8 doesn't offer
it, and is sent nothing.

The per-device toggle `wifi_share` is **on by default** on both sides, since nothing
happens without a tap on each device. Off, on either side, refuses offers both ways and
ends an open one.

It's between a phone or tablet and a PC. Two phones, or two PCs, refuse it.

## 2. Messages

```
t = "wifi.offer"    id = n   b = { offer: bytes(16), ssid: bytes, sec: text, ? hidden: bool }
t = "ok"            re = n                                   // shown to the user, not agreed to yet
t = "wifi.key"      id = n   b = { offer: bytes(16) }        // the receiver, once its user agreed
t = "wifi.key"      re = n   b = { ? key: text }             // no key for "open" and "owe"
t = "wifi.result"            b = { offer: bytes(16), result: text }   // the receiver, no reply
t = "wifi.cancel"            b = { offer: bytes(16) }                 // the sender took it back, no reply
```

All on the control stream, over any connection the two have: a device that needs a
network's password is often the one without a network. The session is encrypted between
the two devices on all of them.

`offer` is random and new for each. `ssid` is the network's name as bytes, which needn't be
text. `sec`:

| `sec` | Network |
|---|---|
| `psk` | WPA2, or WPA2 and WPA3 mixed |
| `sae` | WPA3 only |
| `open` | no password |
| `owe` | no password, encrypted (Enhanced Open) |

Work and school networks (802.1X, Passpoint), WEP and raw 64-digit keys are never sent.

`result` is `joined`, `saved`, `shown` (its user got the password to type in), `exists` (it
was there already), `declined` or `failed`. One a device doesn't know counts as `shown`. It
goes out before the receiver joins the network, which can cut the connection, and it may
never arrive: the sender then says the network was sent, not that it was saved.

## 3. Why the password comes second

The offer has no password in it. The receiver asks for it only after its user agreed, so an
offer that's declined, missed or too old never carried it, and it's never in a notification.

That's how NectarLink's own apps behave. The sender can't check it: a modified device can fetch
the password without asking its user, once the offer reached it. So an offer is made only for a
device its user trusts with the password, and the sender goes by what it knows itself, whether
the password was fetched. When it was and the result is `declined` or `failed`, the offer itself is
refused, or it's cancelled after it, the sender says that the other device got the password.

## 4. Rules

| Rule | Value | Otherwise |
|---|---|---|
| Offers open at once between two devices, whoever made them | 1 | `BUSY` |
| An offer lives | 5 minutes, in memory, on the connection it was made on | `NOT_FOUND` |
| The password is given | once per offer, to the device and on the connection it was made for | `NOT_FOUND` |
| `offer` | never used before by that device, as long as the receiver runs | `BUSY` |
| Offers from one device | at most 5 in 10 minutes | `BUSY` |
| After 3 in a row its user didn't agree to: declined, cancelled, too old or cut off | none from that device for an hour | `BUSY` |
| `ssid` | 1 to 32 bytes | `BAD_MESSAGE` |
| `sec` | one of the four | `UNSUPPORTED` |
| `key` | 8 to 63 characters from 0x20 to 0x7E; there for `psk` and `sae`, not for the others | the receiver answers `failed` |
| The toggle is off | | `DENIED` |

An offer ends with its connection, a cancel, unpairing or the toggle. A receiver that turned
the toggle off answers `declined`. The limits outlive a connection.

## 5. What a receiver does

- It asks its user, and names the device that sent the network. On a PC the question starts
  on **Not now** and takes no yes in its first second. On Android 11 and later the question
  is Android's own window, opened by a tap on a notification.
- It never replaces a network it has. The same name with the same kind of security gives
  `exists`, with another kind `failed`, both only after its user agreed, so an offer can't be
  used to find out what a device has saved. Every name in every saved profile counts. One saved for
  WPA2 and WPA3 mixed is the same kind as `psk` and as `sae`.
- It saves only the network it asked about: the one with that `offer`, name and `sec`.
- The question says when the network is hidden: a device that has it saved asks for it by name,
  in reach or not.
- It answers `failed` at once when it has no way to ask, as with notifications off on a phone and
  NectarLink not open there.
- An `open` or `owe` network is saved so that it isn't joined by itself, where the system
  lets an app say so. The question warns about it.
- Control characters, ones that can't be seen or turn text around, and spaces at either end show
  as marks in the name. The name is never put into a command, and into XML only escaped.
- Neither the name nor the password goes into a log, a report, the Timeline, the clipboard
  history or a file of NectarLink's own. On a lock screen a notification leaves out the name.

## 6. Who can't use it

The local API, AI agents, the command line, Deck actions and automations have no way to
offer or accept a network, and a test keeps it so. A tap a PC makes in its window with the
phone's screen doesn't count as the phone's user agreeing.
