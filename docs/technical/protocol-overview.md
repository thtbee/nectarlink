# Protocol Overview

The NectarLink wire protocol (`nectarlink/0`) runs over a single mutually authenticated QUIC + TLS 1.3 connection per peer (`iroh` `1.3`). It multiplexes control messages, request/response RPCs, bulk file streams, real-time media streams, and unreliable low-latency datagrams without head-of-line blocking between independent features.

## Specification Index (`docs/protocol/`)

The 28 protocol documents (normative v0/v1 service specs alongside drafts and transport notes) live in [`docs/protocol/`](../protocol/v0.md):

| Specification | Capability IDs | Summary |
|---|---|---|
| [`v0.md`](../protocol/v0.md) | `core.ping` (core) | Transport parameters, ALPNs (`nectarlink/0`, `nectarlink-pair/0`), LEB128 + CBOR envelope framing, `hello` / `hello.update` handshake, pairing flows, Continuity Camera, LocalSend v2.1 interop, error codes |
| [`capabilities.md`](../protocol/capabilities.md) | All capabilities | Registry of capability IDs, stream types, and version negotiation rules |
| [`actions.md`](../protocol/actions.md) | `device.ring`, `link.open`, `task.notify`, `pc.power`, `pc.wake` | Find My Phone/PC ring, lock/sleep/hibernate/shutdown, Wake-on-LAN info, open URL, task completion notifications, and pointer to `elevated.usb` |
| [`backup.md`](../protocol/backup.md) | `backup.read`, `backup.show` | Read-only SMS, MMS (with attachments), and call-history backup from phone to PC |
| [`bluetooth.md`](../protocol/bluetooth.md) | (transport) | Opt-in RFCOMM Bluetooth fallback link carrying the `NLQU` QUIC datagram bridge between already-paired devices |
| [`calls.md`](../protocol/calls.md) | `call.state`, `call.control`, `call.incall`, `call.log`, `call.dial`, `call.show` | Live call state events (`ringing`, `active`, `ended`), answer/hangup/decline/in-call controls, dialing, and call log synchronization |
| [`chat.md`](../protocol/chat.md) | `chat.messages` | Short paired-device notes (`chat.message`, `chat.edit`, `chat.delete`) synced onto each device's timeline |
| [`clipboard.md`](../protocol/clipboard.md) | `clip.write`, `clip.share`, `clip.read.auto`, `clip.image` | Text clipboard sync (`clip.set` up to 512 KiB combined UTF-8 across `text`/`html`/`rtf`), bulk image clipboard streams (`clip.image` up to 32 MiB with BLAKE3 verification), and loop suppression |
| [`contacts.md`](../protocol/contacts.md) | `contacts.read`, `contacts.show` | Phone contact synchronization, avatar thumbnails, and phone-number lookup for SMS and call caller-ID resolution |
| [`deck.md`](../protocol/deck.md) | `deck.actions`, `pc.audio` | Programmable macro deck layout sync, live system telemetry (`deck.state`), PC audio device control, and button press execution |
| [`diag.md`](../protocol/diag.md) | `diag.report`, `diag.link` | Cross-device problem report collection (`diag.ask`, `diag.part`, `diag.log`) and link test streams |
| [`elevated-usb.md`](../protocol/elevated-usb.md) | `elevated.usb` | Starting the Android Elevated helper (`InputServer`) and allowlisted grants over USB or verified wireless adb (`elevated.usb.start`, `elevated.usb.ready`) |
| [`files.md`](../protocol/files.md) | `files.transfer` | Multi-file and folder offers (`files.offer`), BLAKE3 digests, byte-offset `.part` resume (`files.accept { have }`), pause, resume (`files.resume`), and cancel (`files.cancel`) |
| [`linux-unlock.md`](../protocol/linux-unlock.md) | `unlock.linux.key`, `unlock.linux.pc` | Biometric P-256 challenge/signature enrollment and unlock for Linux PAM sessions (`unlock.linux.v1.*`) |
| [`media.md`](../protocol/media.md) | `media.control`, `media.remote`, `media.stream`, `media.watch` | Bidirectional Now Playing metadata (`media.state`), cover art thumbnails, playback position, transport commands, and Play on phone streaming |
| [`mic.md`](../protocol/mic.md) | `mic.stream`, `mic.listen` | Phone-as-microphone PCM audio streaming over a dedicated QUIC stream (`mic.start`, `mic.stop`) |
| [`mirror.md`](../protocol/mirror.md) | `mirror.capture`, `mirror.view`, `mirror.input`, `mirror.virtual_display`, `mirror.audio`, `mirror.sound`, … | Phone screen mirroring, reverse PC-to-phone mirroring, per-app virtual display streaming, H.264/H.265 packet framing, touch/key/stylus injection, and audio streaming |
| [`notifications.md`](../protocol/notifications.md) | `notify.mirror`, `notify.live`, `notify.reply`, `notify.sensitive`, `notify.show`, `notify.hide` | Active notification sync (`notif.post`, `notif.dismiss`), inline replies (`notif.reply`), action buttons (`notif.action`), and `MessagingStyle` conversation threads |
| [`photos.md`](../protocol/photos.md) | `photos.read`, `photos.show`, `photos.trash`, `photos.delete.ask` | Recent camera roll index (`photos.list`), on-demand thumbnails (`photos.thumb`), full-resolution pulls (`photos.full`), and trash/delete actions |
| [`proximity.md`](../protocol/proximity.md) | `proximity`, `beacon.proximity`, `beacon.uuid`, `proximity.ask` | Whether the phone is near the PC: notifications held, trusted actions refused and clipboard sync paused while it's away, the BLE beacon it judges by, and "When phone moves away" automations |
| [`recorder.md`](../protocol/recorder.md) | `recorder` | Voice recording file handoff with timestamped markers (`files.offer` with `recording: true`) and PC-side conversion |
| [`remote.md`](../protocol/remote.md) | `input.inject`, `input.gamepad`, `input.gestures`, `input.magnifier` | Presentation remote, low-latency trackpad/keyboard input synthesis over QUIC datagrams and control envelopes, touchpad gestures, magnifier, and gamepad |
| [`sms.md`](../protocol/sms.md) | `sms.read`, `sms.send`, `sms.sims`, `sms.group`, `sms.mark_read`, `sms.mark_unread`, `sms.delete`, `sms.show` | SMS/MMS thread list (`sms.threads`), message history (`sms.messages`), outbound sending (`sms.send`), SIM selection, read-state updates, and incoming message events |
| [`storage.md`](../protocol/storage.md) | `storage.read`, `storage.write`, `storage.thumb`, `storage.mount` | Remote directory listing (`storage.list`), file download (`storage.read`), upload (`storage.write`), thumbnails, rename/move, mkdir, and delete |
| [`toggles.md`](../protocol/toggles.md) | `toggles.read`, `toggles.show`, `toggles.ringer`, `toggles.volume`, `toggles.flashlight`, `toggles.dnd`, `toggles.brightness`, `toggles.wifi`, `toggles.bluetooth`, `toggles.location` | Live phone status telemetry (battery, Wi-Fi, Bluetooth, DND, ringer mode, flashlight, hotspot, cellular signal) and quick-toggle actions |
| [`unlock.md`](../protocol/unlock.md) | `unlock.key`, `unlock.pc`, `unlock.pc.from-phone` | Biometric-gated Windows session unlock key enrollment and release (`unlock.enroll`, `unlock.request`, `unlock.release`, `unlock.forget`, `unlock.from-phone`) |
| [`wallpaper.md`](../protocol/wallpaper.md) | `wallpaper.send` | Streaming the phone's home-screen wallpaper to a paired PC (`wallpaper.watch`, `wallpaper.image`) |
| [`webcam.md`](../protocol/webcam.md) | `camera.stream`, `camera.virtual`, `camera.screen`, `addon.vcam` | Phone-as-webcam video streaming into the virtual camera (`nectarlink_vcam.dll` on Windows) with camera switching, resolution/FPS selection, and torch control |

## Wire Framing (`core/nectarlink-protocol/src/frame.rs`)

All framed streams (the session control stream and per-service RPC headers) use unsigned LEB128 length-prefixed CBOR (`RFC 8949`):

```text
+-------------------------------+-----------------------------------------------+
| length: uleb128 (1..4 bytes)  | payload: CBOR-encoded Envelope (length bytes) |
+-------------------------------+-----------------------------------------------+
```

- **Maximum Frame Size**: `MAX_FRAME_LEN = 1,048,576` bytes (1 MiB). Any frame advertising a length above `1 MiB` or exceeding 4 LEB128 header bytes fails immediately with `FrameError::FrameTooLarge` (`CLOSE_PROTOCOL_ERROR = 2`).
- **Envelope Schema (`src/messages.rs`)**:

```cbor
{
  "t":  text,          ; message type, e.g. "hello", "ping", "notif.post", "files.offer"
  ? "id": uint,        ; correlation ID assigned by sender for request/response RPCs
  ? "re": uint,        ; correlation ID of the request this envelope replies to
  ? "b":  any          ; message-specific CBOR map/struct body
}
```

Unknown fields in `b` are ignored by serde deserializers so minor revisions can add optional fields without breaking compatibility.

## QUIC Stream and Datagram Taxonomy

A `nectarlink/0` session uses four distinct QUIC transport primitives:

| Primitive | Direction | Framing | Typical Consumers |
|---|---|---|---|
| **Control Stream** | First bidirectional stream opened by dialer | Continuous stream of LEB128 + CBOR `Envelope` frames | `hello`, `hello.update`, `ping`/`pong`, `notif.*`, `sms.*`, `calls.*`, `media.*`, `toggles.*`, `actions.*`, `clip.set` |
| **Service / RPC Streams** | Short-lived bidirectional stream per operation | Starts with `StreamHeader { svc, op, v }` CBOR frame, followed by service-specific request/response frames | `photos.thumb`, `photos.full`, `storage.list`, `contacts.sync` |
| **Bulk Data Streams** | Bidirectional or unidirectional stream per transfer | Initial CBOR header (`files.offer`, `clip.image`, `storage.read`, `mirror.start`) followed by raw unframed bytes or media packets until EOF | `files.v0` payloads, `clip.image` bytes, `storage.read`/`write` streams, `camera.result` |
| **QUIC Datagrams** | Unreliable, unordered datagrams | 1-byte or 4-byte signature prefix + compact binary payload | Trackpad pointer deltas (`remote.input.v0`), fast scroll events, and `NLPA` PCM audio frames (`<= 960` bytes) |

## Control Stream Lifecycle and Capability Negotiation

1. **Handshake (`hello`)**: Immediately after opening the control stream, both peers send an `Envelope { t: "hello", b: Hello }` containing (`core/nectarlink-protocol/src/messages.rs`, [`v0.md §5`](../protocol/v0.md#5-session-handshake)):
   - `proto`: Protocol version spoken (`0`).
   - `min`: Oldest protocol version this device still accepts.
   - `app`: App version string (for example `"0.1.7"`).
   - `device`: `DeviceInfo` (`name`, `kind`, `os`, `os_ver`, plus optional `model`, `accent`, `screen`, and pairing-only `install_id`).
   - `caps`: List of currently offered capability identifiers (for example `["core.ping", "files.transfer", "clip.write", ...]`).
   - `power`: `PowerLevel` (`"basic"`, `"assist"`, `"elevated"`, or `"n/a"` on desktop).
   - `localsend` (optional): Sender's LocalSend certificate fingerprint, so the receiver omits it from its nearby LocalSend list.
2. **Active Set Computation**: Each device evaluates the local `CapabilityMatrix` from both peers' announced `caps`, `power`, OS versions, enabled paths, and per-device toggles.
3. **Live Capability Updates (`hello.update`)**: When a user toggles a feature in **Device Settings**, changes power level or device info, or grants a runtime permission on Android, the device sends `Envelope { t: "hello.update", b: HelloUpdate { caps?, power?, device?, allows? } }` on the existing control stream without dropping the QUIC session.
4. **Liveness (`ping` / `pong` and QUIC keep-alives)**: In `nectarlink-core` (`session.rs`), each session checks for incoming traffic evidence every 7 s (`EVIDENCE_WINDOW`) rather than sending unconditional periodic pings. After an initial end-to-end `ping` / `pong` check on the first window, any bytes arriving during a window (including QUIC keep-alives) count as evidence of life and no application-layer `ping` is sent; transport RTT is refreshed every `HEARTBEAT_INTERVAL` (15 s, i.e., every two 7 s ticks). Only a silent 7 s window triggers a `ping { ts }` / `pong { ts }` probe (`3 s` timeout with a `1.5 s` retry), so a peer that stopped answering is detected without adding extra packets on a healthy link. (Peers still answer `ping` whenever asked, so existing peers with other cadences continue to interoperate.) At the transport layer (`node.rs`), QUIC sends a keep-alive every 5 s (`KEEP_ALIVE_INTERVAL`) with a 15 s idle timeout (`IDLE_TIMEOUT`, matching iroh's per-path limits), so an offline device shows within about 15 s without preventing phones from sleeping. mDNS asks the LAN who's there every 30 s (slowing to 300 s while the Android screen is off), and every 700 ms only while a pairing screen shows nearby devices (`Node::set_discovery_fast`); answers go out at once either way. On PCs, mDNS runs on every LAN interface rather than only the one Windows or Linux picks for multicast, often a Hyper-V, WSL or VPN adapter, and a network the PC serves (an interface with no gateway off the default route, such as a hotspot it shares) hears only the PC's IPv4 addresses in its own subnet while every other interface and the IPv6 announcement (sent out an upstream interface then) leave that address out, so a phone on the PC's Wi-Fi isn't told the hotspot address, nor a phone on that hotspot the Wi-Fi one (#1418); phones keep to their default network, so mobile data stays asleep. A pairing code lists the address of the default route first. A session that ends less than 10 minutes in makes the next dial wait, from 1 s doubling up to 2 minutes with jitter (`after_session`); a wake such as a network change or a LAN sighting cuts one wait short at most every 2 minutes, so a link that keeps dropping doesn't reconnect and send its whole state again in a loop. With Connect over mobile data on, the home relay goes to the pkarr relay when it changes and every 5 minutes, from one publisher that outlives the lookups being rebuilt; after a failed publish the next waits 5 s, doubling up to 15 minutes with jitter (`pkarr.rs`).

## Resumable File Transfers (`files.v0`)

Implemented in `core/nectarlink-core/src/transfer.rs` and specified in [`docs/protocol/files.md`](../protocol/files.md).

```text
Sender                                                  Receiver
------                                                  --------
Opens bidirectional stream
Sends StreamHeader { svc: "files", op: "offer", v: 0 }
Sends files.offer {
  id: 42,
  files: [{ idx: 0, name: "video.mp4", size: 104857600, sha256: "<64-hex BLAKE3>" }],
  total: 104857600
}
                                                        Checks <data_dir>/incoming/<peer>/42/0.part
                                                        Finds existing 31,457,280 bytes on disk
                  ◄─── files.accept { id: 42, have: [31457280] } ───
Seeks source file to offset 31,457,280
Streams remaining 73,400,320 raw bytes ──────────────►  Appends to 0.part
                                                        Computes full-file BLAKE3 digest
                                                        Verifies digest == offer.files[0].sha256
                                                        Atomically renames 0.part → Downloads/video.mp4
                  ◄─── files.done { id: 42, ok: true } ─────────────
```

### Integrity, Pause/Resume, and Offline Queueing

- **BLAKE3 Verification**: The `sha256` field in `FileSpec` carries a 64-hex-character BLAKE3 digest computed over the complete file. On resume (`have[idx] > 0`), the receiver first hashes the existing `.part` prefix with `blake3::Hasher` and continues hashing incoming bytes so the full file is verified end-to-end before moving into the user's Downloads folder.
- **Zero-Copy Streaming Buffer**: Bulk streaming uses a 256 KiB chunk buffer (`STREAM_CHUNK_SIZE = 262,144`) over a 16 MiB QUIC stream window, achieving `> 200 MB/s` over local loopback/LAN while updating progress callbacks at most every `50 ms` (`PROGRESS_THROTTLE`).
- **Pause, Resume, and Cancel**:
  - Either side can pause an active transfer by closing the QUIC stream with code `files::PAUSED` (`11`) or sending `files.pause`. Partial `.part` files remain intact on disk.
  - Resuming re-runs `files.offer` with the same `transfer_id`; the receiver reports `have[idx]` from the `.part` file sizes and transmission continues from the exact byte offset.
  - Canceling (`files.cancel` or stream reset `files::CANCELLED = 10`) deletes the staging directory `<data_dir>/incoming/<peer>/<id>/`.
- **Automatic Send Queue Fallback**: If `send_files` is called while the target peer is offline, or if the QUIC transport drops mid-transfer, the transfer is persisted into the SQLite `send_queue` table and automatically resumed when the peer reconnects.

## Real-Time Media Framing (`mirror.v0` & `webcam.v0`)

Implemented in `core/nectarlink-protocol/src/video.rs` and specified in [`docs/protocol/mirror.md`](../protocol/mirror.md) and [`docs/protocol/webcam.md`](../protocol/webcam.md).

### Video Stream Packet Format

After the initial CBOR negotiation (`mirror.start` / `mirror.ready` or `webcam.start` / `webcam.ready`), the bulk media stream switches to a compact 13-byte binary packet header:

```text
+--------------------+---------------+------------------------+-----------------------+
| length: u32 BE     | kind: u8      | time_us: u64 BE        | data: [u8; length-9]  |
| (4 bytes)          | (1 byte)      | (8 bytes)              | (codec payload)       |
+--------------------+---------------+------------------------+-----------------------+
```

- `length`: Total bytes following the 4-byte length field (`1 + 8 + data.len()`), capped at `MAX_VIDEO_PACKET = 8 MiB` (`8,388,608` bytes).
- `kind`:
  - `0` (`VideoKind::Config`): Codec configuration record (SPS/PPS for H.264, VPS/SPS/PPS for H.265, or AV1 sequence header). Cached by the receiver and re-fed upon decoder reset.
  - `1` (`VideoKind::Frame`): Inter-predicted P/B frame.
  - `2` (`VideoKind::Keyframe`): IDR / instantaneous decoder refresh frame.
- `time_us`: Capture presentation timestamp in microseconds.
- **Dynamic Bitrate and Keyframe Recovery**: If the decoder detects packet loss or surface recreation, the receiver sends `mirror.keyframe` or `webcam.control` on the control channel to request an immediate IDR frame without restarting the stream.

### Audio Streaming (`mirror.audio.v0`)

- **Datagram Fast Path (`NLPA`)**: For lowest latency on LAN/USB, 10 ms stereo 48 kHz 16-bit PCM frames (`1920` bytes split into two `<= 960`-byte chunks) are sent as QUIC datagrams prefixed with header tag `b"NLPA"`, sequence `u16`, and timestamp `u64`.
- **Stream Fallback**: When datagrams are unavailable or over constrained paths, audio packets flow over a unidirectional QUIC stream with a `StreamHeader { svc: "mirror.audio", op: "stream", v: 0 }` header followed by length-prefixed `pcm_s16le` or Opus frames.
