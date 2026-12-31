# Administrator prompts on a phone (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

Windows asks "Do you want to allow this app to make changes?" on a desktop of
its own, which an app running as the user can neither see nor click. With this
service, off by default, a phone the user let in shows that prompt and clicks
**Yes** or **No** on it.

The NectarLink app on the PC is **not trusted** here. Any program of the same
user could take its place, and a program that could click **Yes** by itself
would make the prompt worthless. So the two ends are:

- a **helper** that runs as SYSTEM, only while such a prompt is up, and
- the **phone**.

The app only carries their messages. It can hold them back or drop them, which
ends the session. It can't read, change, forge, repeat or reorder them.

## 1. Capability and permission

`input.secure_desktop` is offered by a phone with Android 11 or later and a
biometric Android counts as strong, and by a Windows PC while a phone that may
control it (`remote_input`) is enrolled for the signed-in account.

Not covered, and refused by the helper: the lock screen, the Ctrl+Alt+Del
screen, prompts that want a password, PIN or Windows Hello, and typed text.

`sd.*` messages go between a phone and a PC only, and never over Bluetooth.

## 2. Messages

| Type | Direction | Body |
|---|---|---|
| `sd.enroll.start` | PC → phone | `session` (16 bytes), `host_key` (32) |
| `sd.enroll.phone` | phone → PC | `session`, `phone_key` (32), `share` (32) |
| `sd.enroll.host` | PC → phone | `session`, `share`, `confirm` (32), `sig` (64) |
| `sd.enroll.done` | phone → PC | `session`, `confirm`, `sig` |
| `sd.enroll.end` | either | `session`, `reason` |
| `sd.hello` | PC → phone | `session_id` (16), `width`, `height`, `host_key`, `nonce_h` (32), `eph_pk_h` (32), `sig_h` (64) |
| `sd.join` | phone → PC | `session_id`, `phone_key`, `nonce_p`, `eph_pk_p`, `max_size`, `sig_p` |
| `sd.packet` | either | `session_id`, `seq`, `ciphertext` |
| `sd.end` | either | `session_id`, `reason` |

## 3. Letting a phone in

1. The user turns the switch on at the PC and says yes to Windows' prompt. That
   starts a setup step with administrator rights.
2. The setup step shows a random six-digit code on a desktop only SYSTEM and
   administrators can open, and sends `sd.enroll.start`. If anything else takes
   the screen, the code is dropped.
3. The user types the code on the phone. Both sides run CPace over Ristretto255
   with it, bound to the session and to both devices' keys. The code itself
   never crosses the network.
4. The setup step takes one share for each code, and only from the phone it was
   started for. It shows at most three codes for each approval.
5. The phone checks the PC's confirmation and signature, keeps `host_key`, and
   answers. Only then does the setup step write the phone's key to a part of the
   registry only administrators can change, and add the task that starts the
   helper.

The phone takes a new `sd.enroll.start` only after a code that didn't match, at
most three times. Cancelling, a timeout or any other start makes it wait, from
30 seconds up to an hour, before that PC can ask again. While the code is asked
for, the phone stops showing its screen on that PC, and nothing can be typed
with USB or wireless debugging on.

## 4. A prompt

1. The app starts the task. The task runs the updater, which starts the installed
   app as SYSTEM only when no update is half done and that version says in its own
   file that it knows this: after going back it may be an older one. The helper checks that the session is unlocked, that
   the account and Windows' policy give a Yes or No prompt, and that exactly one
   `consent.exe` and no lock screen is on the secure desktop. It stays bound to
   that one process and exits with it.
2. `sd.hello` is signed with the PC's key, `sd.join` with the phone's. X25519 and
   HKDF-SHA256 over the whole handshake give an AES-256-GCM key for each
   direction.
3. Records are numbered without gaps. One that's missing ends the session.
4. The helper sends `Frame` (a JPEG of the main screen), `Tick` at least every
   500 ms, and `Closed`. The phone shows nothing until a first record decrypts.
5. The phone sends `Grant` naming a frame at most 5 seconds old, then `Input`
   (`Tap`, and the other kinds in `SdInput`), `Ping` and `Close`. Input that
   answers a record older than 1.5 seconds is dropped.
6. Before each picture and each input the helper checks again that the same
   prompt is up on an unlocked session.

A `Tap` carries its place and the click together, so a click can't arrive
without its move.

## 5. On the phone

- `Grant` needs the owner's fingerprint or face, for every prompt. Android asks
  for it, and the phone's PIN isn't taken instead.
- While a prompt or the code is up, the phone takes no taps, keys or pointer from
  any other device (`mirror.input`, `pointer.*`, `remote.input` are answered with
  `DENIED`). Lifting a finger or a mouse button that was down
  still goes through.
- After 1.5 seconds without a record the picture counts as old, and the owner has
  to allow it again.

## 6. Older versions

Without the capability on both sides nothing here is sent, and the phone shows
the notice it had before: answer it on the PC ([mirroring](mirror.md)).
