# Protocol Overview

The NectarLink wire protocol (`nectarlink/0`) runs over a single mutually authenticated QUIC + TLS 1.3 connection per peer (`iroh` `1.3`). It multiplexes control messages, request/response RPCs, bulk file streams, real-time media streams, and unreliable low-latency datagrams without head-of-line blocking between independent features.

## Specification Index (`docs/protocol/`)

The 32 protocol documents (normative v0/v1 service specs alongside drafts and transport notes) live in [`docs/protocol/`](../protocol/v0.md):

| Specification | Capability IDs | Summary |
|---|---|---|
| [`v0.md`](../protocol/v0.md) | `core.ping` (core) | Transport parameters, ALPNs (`nectarlink/0`, `nectarlink-pair/0`), LEB128 + CBOR envelope framing, `hello` / `hello.update` handshake, pairing flows, Continuity Camera, LocalSend v2.1 interop, error codes |
| [`capabilities.md`](../protocol/capabilities.md) | All capabilities | Registry of capability IDs, stream types, and version negotiation rules |
| [`actions.md`](../protocol/actions.md) | `device.ring`, `link.open`, `task.notify`, `pc.power`, `pc.wake` | Find phone/PC ring, lock/sleep/hibernate/shutdown, Wake-on-LAN info, open URL, task completion notifications, and pointer to `elevated.usb` |
| [`backup.md`](../protocol/backup.md) | `backup.read`, `backup.show`, `backup.contacts`, `backup.contacts.show` | Read-only SMS, MMS (with attachments), call-history and contacts backup from phone to PC |
| [`bluetooth.md`](../protocol/bluetooth.md) | (transport) | Opt-in RFCOMM Bluetooth fallback link carrying the `NLQU` QUIC datagram bridge between already-paired devices |
| [`calls.md`](../protocol/calls.md) | `call.state`, `call.control`, `call.incall`, `call.log`, `call.dial`, `call.show` | Live call state events (`ringing`, `active`, `ended`), answer/hangup/decline/in-call controls, dialing, and call log synchronization |
| [`chat.md`](../protocol/chat.md) | `chat.messages` | Short paired-device notes (`chat.message`, `chat.edit`, `chat.delete`) synced onto each device's timeline |
| [`clipboard.md`](../protocol/clipboard.md) | `clip.write`, `clip.share`, `clip.read.auto`, `clip.image` | Text clipboard sync (`clip.set` up to 512 KiB combined UTF-8 across `text`/`html`/`rtf`), bulk image clipboard streams (`clip.image` up to 32 MiB with BLAKE3 verification), and loop suppression |
| [`contacts.md`](../protocol/contacts.md) | `contacts.read`, `contacts.show` | Phone contact synchronization, avatar thumbnails, and phone-number lookup for SMS and call caller-ID resolution |
| [`doorbell.md`](../protocol/doorbell.md) | `doorbell` | Waking a sleeping iPhone's app from its PC over Bluetooth Low Energy: setup, the GATT service, the rings, and the short visit (`nectarlink-visit/0`) that follows |
| [`deck.md`](../protocol/deck.md) | `deck.actions`, `pc.audio`, `pc.audio.outputs`, `pc.brightness` | Programmable macro deck layout sync, live system telemetry (`deck.state`), PC audio device and screen brightness control, and button press execution |
| [`diag.md`](../protocol/diag.md) | `diag.report`, `diag.link` | Cross-device problem report collection (`diag.ask`, `diag.part`, `diag.log`) and link test streams |
| [`elevated-usb.md`](../protocol/elevated-usb.md) | `elevated.usb`, `adb.proof` | Starting the Android Elevated helper (`InputServer`) and allowlisted grants over USB or verified wireless adb (`elevated.usb.start`, `elevated.usb.ready`), and a PC showing a phone its debugging access (`adb.prove`) |
| [`files.md`](../protocol/files.md) | `files.transfer` | Multi-file and folder offers (`files.offer`), BLAKE3 digests, byte-offset `.part` resume (`files.accept { have }`), pause, resume (`files.resume`), and cancel (`files.cancel`) |
| [`linux-unlock.md`](../protocol/linux-unlock.md) | `unlock.linux.key`, `unlock.linux.pc`, `unlock.linux.from-phone` | Biometric P-256 challenge/signature enrollment and unlock for Linux PAM sessions (`unlock.linux.v1.*`) |
| [`media.md`](../protocol/media.md) | `media.control`, `media.remote`, `media.stream`, `media.watch` | Bidirectional Now Playing metadata (`media.state`), cover art thumbnails, playback position, transport commands, and Play on phone streaming |
| [`mic.md`](../protocol/mic.md) | `mic.stream`, `mic.listen` | Phone-as-microphone PCM audio streaming over a dedicated QUIC stream (`mic.start`, `mic.stop`) |
| [`mirror.md`](../protocol/mirror.md) | `mirror.capture`, `mirror.view`, `mirror.input`, `mirror.virtual_display`, `mirror.audio`, `mirror.sound`, … | Phone screen mirroring, reverse PC-to-phone mirroring, per-app virtual display streaming, H.264/H.265 packet framing, touch/key/stylus injection, and audio streaming |
| [`notifications.md`](../protocol/notifications.md) | `notify.mirror`, `notify.live`, `notify.reply`, `notify.sensitive`, `notify.show`, `notify.hide` | Active notification sync (`notify.posted`, `notify.removed`, `notify.dismiss`), replies and action buttons (`notify.action`), and `MessagingStyle` conversation threads |
| [`photos.md`](../protocol/photos.md) | `photos.read`, `photos.show`, `photos.stream`, `photos.place`, `photos.trash`, `photos.delete.ask` | Recent camera roll index (`photos.list`), on-demand thumbnails (`photos.thumb`), full-resolution pulls (`photos.get`), ranged reads to play a video (`photos.read`), and trash/delete actions |
| [`proximity.md`](../protocol/proximity.md) | `proximity`, `beacon.proximity`, `beacon.uuid`, `proximity.ask` | Whether the phone is near the PC: notifications held, trusted actions refused and clipboard sync paused while it's away, the BLE beacon it judges by, and "When phone moves away" automations |
| [`recorder.md`](../protocol/recorder.md) | `recorder` | Voice recording file handoff with timestamped markers (`files.offer` with `recording: true`) and PC-side conversion |
| [`remote.md`](../protocol/remote.md) | `input.inject`, `input.gamepad`, `input.rumble`, `input.gestures`, `input.positions`, `input.hold`, `input.magnifier` | Presentation remote, low-latency trackpad/keyboard input synthesis over QUIC datagrams and control envelopes, touchpad gestures, magnifier, and gamepad |
| [`send-helper.md`](../protocol/send-helper.md) | `send.helper` | A key of its own for an iPhone's share sheet (`send.helper.set`, `send.helper.clear`) and the connection it opens (`nectarlink-send/0`): files, one text or one link, nothing else. Offered by no release yet |
| [`sms.md`](../protocol/sms.md) | `sms.read`, `sms.send`, `sms.sims`, `sms.group`, `sms.history`, `sms.mark_read`, `sms.mark_unread`, `sms.delete`, `sms.show` | SMS/MMS thread list (`sms.threads`), message history (`sms.messages`), outbound sending (`sms.send`), SIM selection, read-state updates, and incoming message events |
| [`storage.md`](../protocol/storage.md) | `storage.read`, `storage.write`, `storage.thumb`, `storage.mount` | Remote directory listing (`storage.list`), file download (`storage.read`), upload (`storage.write`), thumbnails, rename/move, mkdir, and delete |
| [`toggles.md`](../protocol/toggles.md) | `toggles.read`, `toggles.show`, `toggles.ringer`, `toggles.volume`, `toggles.volumes`, `toggles.flashlight`, `toggles.dnd`, `toggles.brightness`, `toggles.auto_brightness`, `toggles.wifi`, `toggles.bluetooth`, `toggles.location` | Live phone status telemetry (battery, Wi-Fi, Bluetooth, DND, ringer mode, flashlight, hotspot, cellular signal) and quick-toggle actions |
| [`unlock.md`](../protocol/unlock.md) | `unlock.key`, `unlock.pc`, `unlock.pc.from-phone` | Biometric-gated Windows session unlock key enrollment and release (`unlock.enroll`, `unlock.request`, `unlock.release`, `unlock.forget`, `unlock.from-phone`) |
| [`administrator-prompt.md`](../protocol/administrator-prompt.md) | `input.secure_desktop` | Seeing and answering a Windows PC's administrator prompt on an enrolled phone (`sd.*`), end to end between the phone and a helper that runs as SYSTEM |
| [`wallpaper.md`](../protocol/wallpaper.md) | `wallpaper.send` | Streaming the phone's home-screen wallpaper to a paired PC (`wallpaper.watch`, `wallpaper.image`) |
| [`wifi.md`](../protocol/wifi.md) | `wifi.join` | One Wi-Fi network its user picked, for the other device to save once its user agrees (`wifi.offer`, `wifi.key`, `wifi.result`, `wifi.cancel`) |
| [`webcam.md`](../protocol/webcam.md) | `camera.stream`, `camera.virtual`, `camera.screen`, `addon.vcam` | Phone-as-webcam video streaming into the virtual camera (`nectarlink_vcam.dll` on Windows) with camera switching, resolution/FPS selection, and torch control |

## Wire Framing (`core/nectarlink-protocol/src/frame.rs`)

All framed streams (the session control stream and per-service RPC headers) use unsigned LEB128 length-prefixed CBOR (`RFC 8949`):

```text
+-------------------------------+-----------------------------------------------+
| length: uleb128 (1..4 bytes)  | payload: CBOR-encoded Envelope (length bytes) |
+-------------------------------+-----------------------------------------------+
```

- **Maximum Frame Size**: `MAX_FRAME_LEN = 1,048,576` bytes (1 MiB). Any frame advertising a length above `1 MiB` or exceeding 4 LEB128 header bytes fails at once with `ProtocolError::FrameTooLarge`, and the session closes with the `FRAME_TOO_LARGE` code ([`v0.md` §8](../protocol/v0.md)).
- **Envelope Schema (`src/envelope.rs`)**:

```cbor
{
  "t":  text,          ; message type, e.g. "hello", "ping", "notify.posted", "files.offer"
  ? "id": uint,        ; correlation ID assigned by sender for request/response RPCs
  ? "re": uint,        ; correlation ID of the request this envelope replies to
  ? "b":  any          ; message-specific CBOR map/struct body
}
```

Unknown fields in `b` are ignored by serde deserializers so minor revisions can add optional fields without breaking compatibility.

## QUIC Streams and Datagrams

A `nectarlink/0` session uses three QUIC primitives:

| Primitive | Direction | Framing | What uses it |
|---|---|---|---|
| **Control stream** | The first bidirectional stream, opened by the dialer | CBOR `Envelope` frames, one after another | Everything small: `hello`, `ping`, notifications, texts, calls, media state, quick settings, text clipboard, requests and their answers |
| **Service streams** | One bidirectional stream per transfer or live stream | A `StreamHeader { svc, op, v }` frame, then what that service's document says: more envelopes, raw bytes or media packets | `files`, `clip` (images), `storage`, `photos`, `mirror`, `webcam`, `mic`, `backup` and others |
| **Datagrams** | Unreliable, either way | A short tag, then a compact body | Pointer movement, the pen, and small sound frames |

The registry of stream types is in [`capabilities.md`](../protocol/capabilities.md). Each message, its fields and its limits are described once, in the document of the service it belongs to: write a client from those, not from this page.

## Control Stream Lifecycle and Capability Negotiation

1. **Handshake (`hello`)**: Immediately after opening the control stream, both peers send an `Envelope { t: "hello", b: Hello }` containing (`Hello` in `core/nectarlink-protocol/src/messages/core_types.rs`, [`v0.md §5`](../protocol/v0.md#5-session-handshake)):
   - `proto`: Protocol version spoken (`0`).
   - `min`: Oldest protocol version this device still accepts.
   - `app`: App version string (for example `"0.1.7"`).
   - `device`: `DeviceInfo` (`name`, `kind`, `os`, `os_ver`, plus optional `model`, `accent`, `screen`, and pairing-only `install_id`).
   - `caps`: List of currently offered capability identifiers (for example `["core.ping", "files.transfer", "clip.write", ...]`).
   - `power`: `PowerLevel` (`"basic"`, `"assist"`, `"elevated"`, or `"n/a"` on desktop).
   - `localsend` (optional): Sender's LocalSend certificate fingerprint, so the receiver omits it from its nearby LocalSend list.
2. **Active Set Computation**: Each device evaluates the local `CapabilityMatrix` from both peers' announced `caps`, `power`, OS versions, enabled paths, and per-device toggles.
3. **Live Capability Updates (`hello.update`)**: When a user toggles a feature in **Device Settings**, changes power level or device info, or grants a runtime permission on Android, the device sends `Envelope { t: "hello.update", b: HelloUpdate { caps?, power?, device?, allows? } }` on the existing control stream without dropping the QUIC session.
4. **Liveness (`ping` / `pong` and QUIC keep-alives)**: In `nectarlink-core` (`session.rs`), each session checks for incoming traffic evidence every 7 s (`EVIDENCE_WINDOW`) rather than sending unconditional periodic pings. After an initial end-to-end `ping` / `pong` check on the first window, any bytes arriving during a window (including QUIC keep-alives) count as evidence of life and no application-layer `ping` is sent; transport RTT is refreshed every `HEARTBEAT_INTERVAL` (15 s, i.e., every two 7 s ticks). Only a silent 7 s window triggers a `ping { ts }` / `pong { ts }` probe (`3 s` timeout with a `1.5 s` retry), so a peer that stopped answering is detected without adding extra packets on a healthy link. (Peers still answer `ping` whenever asked, so existing peers with other cadences continue to interoperate.) At the transport layer (`node/mod.rs`, applied in `node/endpoint.rs`), QUIC sends a keep-alive on each quiet path every 5 s (`KEEP_ALIVE_INTERVAL`), so an offline device shows within about 18 s. While a phone's screen is off and nothing runs over a link on the local network, both ends let it rest (`session/rest.rs`, [`v0.md` §7.1.1](../protocol/v0.md#711-a-link-that-rests)): a keep-alive every 50 s, and silence counts only once something was sent. A phone that leaves meanwhile shows as offline within about 70 s. A PC where something waits for the phone to disconnect (`Node::set_waits_for_disconnect`) keeps its side lively and notices as before, and so does a phone whose notifications are quiet because its user is at the PC. The connection itself allows 180 s of silence (`IDLE_TIMEOUT`), as that can't be changed once it's made; the paths' own limits can, through a patched iroh (`third_party/iroh`). mDNS asks the LAN who's there every 30 s (slowing to 300 s while the Android screen is off), and every 700 ms only while a pairing screen shows nearby devices (`Node::set_discovery_fast`); answers go out at once either way. On PCs, mDNS runs on every LAN interface rather than only the one Windows or Linux picks for multicast, often a Hyper-V, WSL or VPN adapter; phones keep to their default network, so mobile data stays asleep. A pairing code lists the address of the default route first. A session that ends less than 10 minutes in makes the next dial wait, from 1 s doubling up to 2 minutes with jitter (`after_session`); a wake such as a network change or a LAN sighting cuts one wait short at most every 2 minutes, so a link that keeps dropping doesn't reconnect and send its whole state again in a loop. With Connect over mobile data on, the home relay goes to the pkarr relay when it changes and every 5 minutes, from one publisher that outlives the lookups being rebuilt; after a failed publish the next waits 5 s, doubling up to 15 minutes with jitter (`pkarr.rs`).

## Where to Read On

- **File transfers** (offers, BLAKE3 digests, resuming from a byte offset, pausing, cancelling, the send queue): [`files.md`](../protocol/files.md), implemented in `core/nectarlink-core/src/transfer/`.
- **Video and sound packets** (the 13-byte packet header, config, frame and keyframe packets, asking for a keyframe): [`mirror.md` §3](../protocol/mirror.md) and [`webcam.md` §3](../protocol/webcam.md), implemented in `core/nectarlink-protocol/src/video.rs`.
- **Errors and close codes**: [`v0.md` §8](../protocol/v0.md).
- **Pairing**: [`v0.md` §9](../protocol/v0.md) and [Security model](security-model.md).
