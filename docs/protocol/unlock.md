# Unlock the PC with the phone (draft)

> Status: **draft**, in use by the Windows and Android apps. See
> [ADR 0009](../adr/0009-unlock-with-phone.md) for the design, the threat model
> and the open questions. Builds on [protocol v0](v0.md). License: CC BY 4.0.

A phone lets a paired PC unlock its locked Windows session after the phone's
owner confirms with a strong biometric. The PC keeps the user's Windows
password only sealed under a key `K`; the phone keeps `K` only wrapped by a
non-exportable Keystore key that needs a biometric for each use.

## 1. Capabilities and toggle

| Capability | Offered by | Meaning |
|---|---|---|
| `unlock.key` | Phone | Can hold a wrapped key for a PC and release it after a strong biometric |
| `unlock.pc` | PC | Can unlock its locked session with a phone |
| `unlock.pc.from-phone` | PC | Takes `unlock.from-phone`: a phone may ask it to start an unlock |

Both devices have an `unlock` per-device toggle, **off by default**. The
requests below are refused when it's off on the receiving side (with
`UNSUPPORTED` for `unlock.enroll` and `unlock.request`), and only accepted on a
direct local path (LAN or USB), never over a relay. Local is judged by the
address packets come from, which devices passing traffic on between two
networks can imitate (ADR 0009): the biometric is what protects an unlock.

## 2. Messages

On the control stream.

```
t = "unlock.enroll"   id = n   b = { pc_name: text, user_name: text, user: text, key: bytes(32) }
t = "unlock.wrapped"  re = n   b = { wrapped: bytes }
t = "unlock.request"  id = n   b = { request: bytes(16), pc_name: text, user_name: text, user: text, wrapped: bytes }
t = "unlock.release"  re = n   b = { request: bytes(16), key: bytes(32) }
t = "unlock.forget"            b = { user?: text }
t = "unlock.from-phone" id = n   (no body; the answer is the same type with re = n)
```

### 2.1 `unlock.enroll` (PC to phone)

Sent once the user has turned it on in the PC's Settings and typed their
Windows password there. `user` is the Windows security identifier, `user_name`
what the phone shows. The phone asks its owner ("Let <pc_name> unlock with
your fingerprint for <user_name>?"); after a strong biometric it wraps `key`
with its Keystore key and answers `unlock.wrapped`. Errors: `DENIED` when
declined or the connection isn't local, `UNSUPPORTED` when unlocking is off for
this PC or the phone has no strong biometric.

The PC seals the password under `key` (AES-256-GCM, associated data binding the
PC, the phone and `user`), keeps the sealed password and `wrapped`, and
forgets `key`.

### 2.2 `unlock.request` (PC to phone)

Sent when the user picks "Unlock with <phone>" on the lock screen. `request` is
random and single use; the phone must answer within 30 seconds. `user` names
the Keystore key to use; `pc_name` and `user_name` are what the prompt shows. The phone
shows its biometric prompt ("Unlock <pc_name> for <user_name>?", with the
account left out while the phone's lock screen is up), unwraps `wrapped`, and
answers `unlock.release` with the same `request` and `key`.
Errors: `DENIED` when the owner declined (Cancel, backing out of the prompt, or
too many wrong fingers) or didn't answer, `UNLOCK_DISMISSED` when the prompt
closed without the owner's answer (the phone's system cancelled it, or its
screen went away), `UNSUPPORTED` when
unlocking is off for this PC, `UNLOCK_AWAY` when the phone doesn't see the
connection as local, `UNLOCK_RESTING` when the phone has stopped asking its
owner for a while after too many unconfirmed prompts, `NOT_FOUND` when the
Keystore key is gone (for example after a new fingerprint: the PC asks the user
to enroll again). Phones before 0.1.7 send `DENIED` for all but the last, with
the message `unlocking is off` or `too many tries` for two that aren't a
decline; a PC treats those two exactly as `UNSUPPORTED`.

The PC opens the sealed password with `key`. Only `DENIED`, no answer in time,
or a key that doesn't open the password count as failures; five failures in 15
minutes lock the feature for 15 minutes. The phone's own count stays when the PC is
unpaired and paired again. For any other answer the PC goes on to
its next enrolled phone; after `UNLOCK_DISMISSED` with none left, it says the
unlock wasn't confirmed. The phone's own count of unconfirmed prompts leaves out
the same answers. `UNLOCK_AWAY`, `UNLOCK_RESTING` and `UNLOCK_DISMISSED` are
codes of this feature only; a receiver that doesn't know them treats them as
any other error.

### 2.3 `unlock.forget` (either way)

Ends it: the phone deletes its Keystore key for this PC (or for `user`), the PC
deletes the sealed password and the wrapped key. Sent when either side turns
the toggle off or unpairs. A device that can't send it because the other one
isn't connected (or the send fails) sends it at their next connection, unless
that user enrolls again first or unlocking is turned back on for that device.
The other side may already be online and send an `unlock.request` before it
arrives; a phone with unlocking off answers that with `UNSUPPORTED`.

Both requests can take as long as the phone's owner does, so a receiver handles
them off the control stream (they never hold up other messages).

Limits: names are 1 to 128 bytes without control characters; `user` is a
security identifier (ASCII letters, digits and `-`, at most 184 bytes); keys
are 32 bytes, request IDs 16, a wrapped key at most 256.

### 2.4 `unlock.from-phone` (phone to PC)

Sent when the user taps **Unlock PC** on the phone, only to a PC offering
`unlock.pc.from-phone`, with the toggle on and on a direct local path. It
carries no secret: a PC that takes it notes the request for a few seconds, and
its lock screen then sends the phone an ordinary `unlock.request`, with all of
section 2.2's rules. The PC answers an empty `unlock.from-phone`, or `DENIED`
with one of these messages saying which check failed:

| Message | Meaning |
|---|---|
| `from-phone: off` | Unlocking is off on the PC for this phone |
| `from-phone: away` | The PC doesn't see the connection as local |
| `from-phone: not locked` | The session isn't locked |
| `from-phone: password first` | Nobody has typed the password since NectarLink started on the PC |
| `from-phone: not enrolled` | The signed-in user isn't set up to unlock with this phone |
| `from-phone: not ready` | The PC can't unlock with a phone right now (its unlock service isn't running) |
| `from-phone: busy` | A request from a phone is already waiting |
| `from-phone: too often` | Phones asked too often without an unlock that worked: the PC takes no more for some minutes (from 0.1.9) |

A phone matches the message exactly; any other `DENIED` (PCs before 0.1.7
send `unlock needs an enrolled phone and a locked session`) is a plain refusal.
The code stays `DENIED` so phones before 0.1.7 keep showing their one text.
Nothing about the user's account is in the message.

## 3. Privacy and logging

`key`, `wrapped` and the password are never logged, shown or written anywhere
but where section 2 says. The phone's prompt always names the PC and the user,
so a request can't be passed off as something else.
