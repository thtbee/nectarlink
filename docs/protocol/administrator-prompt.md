# Administrator prompts on a phone (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

Windows asks "Do you want to allow this app to make changes?" on a desktop of
its own, which an app running as the user can neither see nor click. With this
service, off by default, a phone the user let in shows that prompt, and its owner
answers **Yes** or **No** to it. Each **Yes** takes the owner's finger.

The NectarLink app on the PC is **not trusted** here. Any program of the same
user could take its place, and a program that could press **Yes** by itself
would make the prompt worthless. So the two ends are:

- a **helper** that runs as SYSTEM, only while such a prompt is up, and
- the **phone**.

The app only carries their messages. It can hold them back or drop them, which
ends the session. It can't read, change, forge, repeat or reorder them.

## 1. Capability and permission

`input.secure_desktop` is offered by a phone with Android 11 or later and a
fingerprint Android counts as strong, and by a Windows PC while a phone that may
control it (`remote_input`) is enrolled for the signed-in account.

Not covered, and refused by the helper: the lock screen, the Ctrl+Alt+Del
screen, and prompts that want a password, PIN or Windows Hello. A phone can press
**Yes** or **No** and nothing else: no pointer, no keys, no text.

`sd.*` messages go between a phone and a PC only, and never over Bluetooth.

## 2. Messages

| Type | Direction | Body |
|---|---|---|
| `sd.enroll.start` | PC → phone | `session` (16 bytes), `host_key` (32) |
| `sd.enroll.phone` | phone → PC | `session`, `phone_key` (32), `answer_key` (65), `share` (32) |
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
3. The phone says that the PC asks. Any paired Windows PC can, so nothing else
   happens until the owner opens the code box there.
4. The user types the code on the phone, which makes a new P-256 key in its
   keystore (the **answer key**). The key never leaves the secure hardware, needs a
   strong biometric for every single use, and is gone once a fingerprint is added.
5. Both sides run CPace over Ristretto255 with the code, bound to the session, to
   both devices' keys and to the answer key. The code itself never crosses the
   network, and a relay that swaps the answer key makes the check fail.
6. The setup step takes one share for each code, and only from the phone it was
   started for. It shows at most three codes for each approval.
7. The phone checks the PC's confirmation and signature, keeps `host_key`, and
   answers. Only then does the setup step write the phone's key and its answer key
   to a part of the registry only administrators can change, and add the task that
   starts the helper.

The phone takes a new `sd.enroll.start` only after a code that didn't match, at
most three times. Cancelling, a timeout or any other start makes it wait, from
30 seconds up to an hour, before that PC can ask again. So does the third ask in a
row that the PC takes back or that ends with its connection. While the code box is
open, the phone stops showing its screen on that PC, and nothing can be typed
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
5. The phone sends `Yes`, `No`, `Ping` or `Close`. `Yes` and `No` name the newest
   record the phone had: one that answers a record older than 1.5 seconds is
   dropped. The first answer that counts is the only one, and ends the session.
6. `Yes` carries an ECDSA P-256 signature (SHA-256, DER) by the answer key over

   `"nectarlink-sd-v1-answer" 0x00 | version (1) | session_id | nonce_h | host_key | phone_key | SHA-256 of the handshake | "yes"`

   `nonce_h` is the PC's random number for this prompt. The helper checks the
   signature with the answer key it took together with the code. Without a good one
   it presses nothing and ends the session. `No` needs no signature.
7. The helper looks for the prompt's **Yes** and **No** itself, by what Windows
   calls them, in the one `consent.exe` it's bound to, and presses the one that was
   answered. If it can't find exactly these two, it doesn't start, and the phone
   keeps its plain notice.
8. Before each picture and before it presses a button the helper checks again that
   the same prompt is up on an unlocked session.

## 5. On the phone

- **Yes** and **No** are the phone's own buttons. The picture is only to look at, so
  it's always clear which of the two a finger is asked for.
- The finger comes after **Yes** and lets one signature through. A face isn't
  taken: it counts as soon as the owner looks at the phone, and the confirm button
  after it can be pressed by a computer with debugging access (adb). Where Android
  can't tell a face from a finger, the phone asks its fingerprint sensor alone.
- No other app's window may lie over the prompt or the code box.
- While a prompt or the open code box is up, the phone takes no taps, keys or
  pointer from any other device (`mirror.input`, `pointer.*`, `remote.input` are
  answered with `DENIED`). What only lets go of a finger or a button that was down
  still goes through. `pointer.motion` and `pointer.act` are counted and not done, so
  the mouse goes on right after the prompt. A PC that only asks for the code changes
  nothing.
- After 1.5 seconds without a record the picture counts as old, and no answer is
  sent until it's live again.
- One prompt at a time: a second PC's is answered with `busy`.

**What's left:** a program with debugging access to the phone can press buttons and
show things there, but it has no finger. It could open the question for its own
prompt, or show the owner a false picture, and hope for a touch. The owner has to
touch the sensor for it.

## 6. Older versions

Without the capability on both sides nothing here is sent, and the phone shows
the notice it had before: answer it on the PC ([mirroring](mirror.md)).
