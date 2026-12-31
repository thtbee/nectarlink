# Linux session unlock v1

A Linux desktop advertises `unlock.linux.pc`, and a phone with biometric
signing support (Android, or an iPhone with Face ID or Touch ID) advertises
`unlock.linux.key`. Enrollment and signing
require an authenticated paired session, the per-device `unlock` toggle on both
sides, and a selected direct LAN or USB path. An inactive USB path, an internet
address, a tailnet, and a relay do not qualify. Peers using the Windows password
vault continue to use [its existing wire messages](unlock.md).

## Requests and replies

Requests use the normal envelope ID and reply correlation. The fields below
are CBOR values in the body. Device IDs are 32-byte strings. UIDs must be
nonzero.

| Message | Direction | Body and response |
| --- | --- | --- |
| `unlock.linux.v1.enroll` | PC → phone | `pc`, `phone`, `uid` (unsigned 32-bit), and `user_name` (1–128 UTF-8 bytes without control characters). The phone displays the PC's paired name and confirms the account with its owner. |
| `unlock.linux.v1.enrolled` | phone → PC | `public_key` is a 65-byte uncompressed P-256 point (0x04, 32-byte X, 32-byte Y). The local administrator decides whether to trust it. |
| `unlock.linux.v1.sign` | PC → phone | `pc`, `phone`, `uid`, and `nonce` (32-byte string). The phone uses the account label it confirmed during enrollment and asks for a fresh biometric. |
| `unlock.linux.v1.signed` | phone → PC | `signature` is the DER-encoded ECDSA P-256/SHA-256 signature. |
| `unlock.linux.v1.cancel` | PC → phone | Unsigned 64-bit request ID of the pending enrollment or signing attempt on this same session. This one-way message has no envelope ID or reply. |
| `unlock.linux.v1.forget` | PC → phone | `{"user": {"uid": …}}` removes one account key, or the CBOR text `"all"` removes all the authenticated PC's keys. The phone replies with `ok` after the platform processes removal. |
| `unlock.linux.v1.from-phone` | phone → PC | No body. Asks the PC's lock screen to begin an attempt ([below](#starting-from-the-phone)). The PC replies with the same type and no body. |

Invalid requests, unsupported capabilities, missing keys, and a denied
biometric return an error. The phone compares both device IDs to the session's
authenticated PC and its own identity before opening a prompt. The signing
request carries no display labels. The phone keeps one Linux biometric prompt
active at a time and backs off after repeated refusals or timeouts, but not
after prompts its system closed before the owner answered, which it answers
with `DENIED` uncounted. It goes on backing off when the PC is unpaired and
paired again. Both sides
recheck consent, pairing, capabilities, and path after a successful response.
They discard a pending attempt if the connection leaves the selected local
path for a nonlocal route or loses its path event history. The PC also cancels
when its local caller disconnects or the request times out. The phone closes
its biometric prompt and discards the staged key, leaving any previous
enrollment intact. A cancel cannot affect requests on a different session or
remove an existing key.
Turning the feature off or unpairing clears the phone's keys when the phone
receives the change. A PC that turns it off, or removes an account's key,
while the phone isn't connected sends `unlock.linux.v1.forget` at their next
connection, unless that account enrolls again first or the feature is turned
back on for that phone. Administrator removal revokes the local PAM enrollment
even when the phone is offline.

## A phone that's asleep

An iPhone's system stops the app whenever it isn't open
([v0 §5.1](v0.md#51-devices-that-sleep)). A lock screen can ask its PC to hold a
request for such a phone: nothing is sent until the phone connects again, and
then the PC sends an ordinary `unlock.linux.v1.sign`. If the connection ends
before the answer because the app was stopped again, the PC sends the same
challenge at the next one. All of it stays within the verifier's 30 seconds. A
phone that isn't asleep isn't waited for.

The connection may be a moment old by then. An iPhone waits up to 2 seconds for
its direct path before it checks it. It isn't its owner's refusal when the path
isn't direct yet (`DENIED` with the text `the connection is not local`) or the
prompt from before is still closing (`BUSY`), so the PC asks again, for up to 5
seconds on one connection. `DENIED` with `closed without an answer` means that
the phone's system closed the prompt: the PC asks again only if that connection
then ends, because the app left the screen. Any other refusal is final.

## Starting from the phone

A PC advertises `unlock.linux.from-phone` only while its lock screen waits for
the phone, so the capability comes with locking and goes with unlocking. It
advertises it only to a phone for which its `unlock` toggle is on. That the PC is
locked is no secret among its paired phones: `locked` in `deck.state` tells them.
The phone then may send `unlock.linux.v1.from-phone`,
with its own toggle on and on a direct local path.

The request carries nothing and grants nothing. It makes the waiting lock
screen begin an ordinary attempt, with a challenge of its own, which the phone
signs after its biometric. The PC never unlocks because of the request, or
because a phone is near.

The PC refuses with `DENIED` and one of these texts from
[unlock §2.4](unlock.md): `from-phone: off`, `from-phone: away`,
`from-phone: not locked` (no lock screen waits), `from-phone: not enrolled`
(another phone is enrolled for the account), `from-phone: not ready`,
`from-phone: busy` (an attempt is already running). A body is `BAD_MESSAGE`. A
PC takes the request from a phone or tablet only.

### On the PC

The lock screen reaches NectarLink through the socket the PAM module uses,
`nectarlink-phone-unlock.sock` in the session's runtime directory. A request is
a 4-byte big-endian length and a JSON object with `"version": 2`.

| Operation | Fields | Answer |
| --- | --- | --- |
| `sign` | `challenge`; `wait_asleep` (optional, `true` to hold the request for a sleeping phone) | One JSON object with `signature` |
| `wait` | `phone`: the enrolled phone's ID | Lines of JSON, each `{"version": 2, "event": …}`: `waiting` at once, `start` each time the phone asks, `replaced` before the line ends because a newer lock screen waits |

The open `wait` line is what says that the screen is locked. It ends when the
lock screen closes it. Only the session's own user can connect.

## Signed transcript

Concatenate these fields in order, without a length prefix or CBOR encoding.

1. ASCII `nectarlink/linux-unlock/v1` followed by one NUL byte.
2. The PC ID as 32 raw bytes.
3. The phone ID as 32 raw bytes.
4. The UID as four unsigned big-endian bytes.
5. The nonce as 32 raw bytes.

The PAM verifier owns the random nonce, the 30-second monotonic deadline,
and the enrolled public key. It verifies the signature against the exact
challenge and checks that the enrollment is still current before accepting
the response for that transaction.
