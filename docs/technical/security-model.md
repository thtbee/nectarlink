# Security Model

NectarLink uses an end-to-end encrypted, mutually authenticated peer-to-peer security model with no central user accounts and no cloud storage. Every connection is authenticated at the transport layer by static Ed25519 device identities and authorized at the application layer by per-device capability toggles and interactive runtime consent gates.

The project's own review of 0.1.5, kept as history, is in [`docs/SECURITY-REVIEW.md`](../SECURITY-REVIEW.md). There has been no outside review yet.

## Threat Model

| Adversary / Environment | Assumed Capabilities | Mitigations |
|---|---|---|
| Untrusted LAN / Public Wi-Fi | Can eavesdrop, replay, inject, or MITM UDP/TCP packets; can broadcast spoofed mDNS records | QUIC + TLS 1.3 (`iroh`) with mutual Ed25519 certificate verification; pairing requires either an out-of-band 128-bit QR secret (`HMAC-SHA256`) or a commitment-bound 6-digit SAS confirmed on both screens |
| Compromised Relay Server (**Connect over mobile data** / `away_mode`) | Can observe outer UDP packet sizes/timing and drop traffic | End-to-end TLS 1.3 termination between peer `DeviceId` keys; relay never possesses session keys; `storage` without `remote_files` is blocked on `ConnectionPath::Relay` |
| Malicious Web Page on Local PC | Can send cross-origin `fetch` / `XMLHttpRequest` / `WebSocket` requests to `127.0.0.1:53320` | Local HTTP API is disabled by default; requires a 256-bit Bearer token in the `Authorization` header (constant-time verified) and rejects any request carrying an `Origin` header |
| Unprivileged Local App on Android | Can attempt to connect to local ports or read app storage | Elevated helper (`InputServer`) binds loopback only (`::1`, else `127.0.0.1`, on an ephemeral port). App and helper share a 192-bit `SecureRandom` token made at each start, which never crosses the connection: each side answers the other's nonce with an HMAC-SHA256 over both nonces, both addresses and ports of that connection, its role and (for the app) the first line, compared in constant time (`HelperProof`). Signing in is limited to 3 seconds and has its own few places (`HelperDoor`) |
| Another App Reaching NectarLink's Shizuku Service (Elevated through Shizuku, `elevated/ShizukuShell.kt`) | Gets hold of the Binder of the process Shizuku runs for NectarLink, as the shell user or as root, and asks it to run commands | Shizuku hands that Binder only to NectarLink, and `ShizukuShell` answers only NectarLink's own UID and Shizuku's. It runs nothing it's given as a command line: only the grants Elevated needs for NectarLink's own package (`pm grant`, `appops set … allow`, `cmd notification allow_listener|allow_dnd`, checked word by word) as argument lists, and `InputServer` from NectarLink's own APK with a 48-hex token. When Shizuku runs as root, so does this process, but the helper never does: `RootToShell` starts it through the phone's own `su`, or by switching the user itself, as UID 2000 with only the groups of `adb shell`, no capabilities and, where the phone allows it, the shell's SELinux context. Each way first shows who a trial command runs as, and the helper's own command looks again. The root process ends as soon as the app has reached the helper. It and the helper outlive NectarLink's own process, so Elevated comes back when Android restarts the app in the background (#1246); the app reconnects to the helper only after `HelperProof`, with a token saved in its private storage (never backed up), and turning Elevated off, the connection service off, or a new install ends both. The helper also stops itself once NectarLink's APK is gone, and after an hour without the app, however it was started |
| Offline Disk Inspection | Read access to the data folder (`%LOCALAPPDATA%\Nectarlink`, `~/Library/Application Support/Nectarlink`, `~/.local/share/Nectarlink` or Android's app data directory) | Private identity key (`identity.key`) and clipboard vault (`clipboard_history.enc`, `clipboard_images/*.enc`), and a PC's notification history (`notification-history.enc`, `notification-cleared.enc`), are sealed using Windows DPAPI (`CryptProtectData`, tied to the Windows user logon credential), the macOS login Keychain (AES-256-GCM under a Keychain-held key) or Android Keystore AES-256-GCM (hardware-backed when supported by the device). **On Linux they aren't sealed:** they rely on `0600` permissions, so use full-disk encryption if this matters to you. **Not sealed on any system:** `nectarlink.db` holds notes between devices, links and file names and paths as plain text, and of chats from apps' notifications the app and times (messages, names and pictures are sealed) |
| Paired Device Exceeding Intended Access | Attempts to invoke disabled capabilities, traverse outside shared paths, or start silent screen/input capture | Inbound dispatch takes a request only from the kind of device it is for (`features::takes_message`, by what the peer was when it was paired), each handler then checks its per-device switch (`Shared::toggle_on`), canonicalizes file paths, and gates sensitive sessions (`pc_mirror`, `remote_input`, first-time `storage`, `webcam`) behind explicit user confirmation |

## Cryptographic Device Identity

Implemented in `core/nectarlink-core/src/identity.rs`.

- Each installation generates a 32-byte Ed25519 secret key (`iroh::SecretKey`) using the OS CSPRNG (`rand::rng()`).
- The corresponding 32-byte Ed25519 public key (`iroh::EndpointId`) serves as the canonical `DeviceId` (rendered in logs and URIs as z-base-32, with a 16-character `short()` prefix for UI display).
- On disk, `identity.key` is stored with a 5-byte header:
  - Bytes `0..4`: Signature `NLK1` (`b"NLK1"`).
  - Byte `4`: `KeyProtector` ID (`0` = `PlainKeyProtector`, used on Linux and by the headless CLI and tests, `1` = Windows DPAPI, `2` = macOS Keychain).
  - Bytes `5..`: Sealed ciphertext.
- **Windows OS Account Protection (`DpapiKeyProtector`)**: Calls Win32 `CryptProtectData` and `CryptUnprotectData` (`CRYPTPROTECT_UI_FORBIDDEN`) bound to the current Windows user logon credential with domain separation entropy `b"nectarlink/identity/v1"`.
- **macOS Keychain Protection (`KeychainKeyProtector`)**: Keeps a random 256-bit key-encryption key in a `kSecClassGenericPassword` item (`service = app.nectarlink.identity`, `account = key-encryption-key-v1`) in the login Keychain, created on first use, and seals every payload with AES-256-GCM (`ring`) as `12-byte nonce || ciphertext || tag` with associated data `b"nectarlink/keychain/v1"`. Only the Keychain item opens the data; a copy of the data folder, or a removed Keychain item, leaves it unreadable. Security.framework is called directly, so no extra crate is added. Unsigned development builds change code identity on every rebuild, so macOS may ask to allow Keychain access again; signed release builds ask once.
- **Android Keystore Protection (`KeystoreKeyProtector.kt`)**: Generates a non-exportable 256-bit AES-GCM key (`alias = "nectarlink.identity.v1"`) inside `AndroidKeyStore` (`PURPOSE_ENCRYPT | PURPOSE_DECRYPT`, `BLOCK_MODE_GCM`, `ENCRYPTION_PADDING_NONE`, which may be hardware-backed on devices with StrongBox or TEE) and seals secrets as `12-byte IV || ciphertext || 128-bit auth tag`.
- **Linux**: there's no platform protection yet. `identity.key` is created with `0600` permissions and stored unsealed, and the core logs `device key is stored without platform protection`.
- Legacy raw 32-byte key files are migrated into the `NLK1` format on first load. On macOS only, an `NLK1` method-`0` file is re-sealed with the Keychain protector in place, keeping the existing `DeviceId` (the device does not have to pair again). Windows and Linux still refuse a method-`0` file: re-sealing one there would adopt a plain key dropped into the data folder as that device's identity.

## Pairing Protocols (`ALPN_PAIR = "nectarlink-pair/0"`)

Implemented in `core/nectarlink-protocol/src/pairing.rs` and `core/nectarlink-core/src/pairing.rs`. Pairing runs over a dedicated QUIC ALPN (`nectarlink-pair/0`) and enforces a 5-minute expiration (`PAIRING_TTL = 300s`) and a maximum of 5 failed code comparisons per device (`MAX_FAILED_ATTEMPTS = 5`) before invalidating the pairing session.

### 1. QR Code Pairing Flow

```text
Host (displays QR)                                      Joiner (scans QR)
------------------                                      -----------------
Generates 128-bit secret S (16 bytes)
Encodes nectarlink://pair?v=0&id=<host_id>&s=<base64url_S>&n=<name>&a=<ip:port>

                  ◄─── QUIC + TLS 1.3 (ALPN: nectarlink-pair/0) ───
                  ◄─── pair.request { id, name, kind, proof } ─────
                       where proof = HMAC-SHA256(S,
                         "nectarlink-pair-v0" || joiner_id || host_id)

Verifies TLS peer == joiner_id
Verifies HMAC proof in constant time
                  ──── pair.accept { id, name, kind } ────────────►
                  ◄─── pair.done ──────────────────────────────────
Persists peer to SQLite                                 Persists peer to SQLite
Closes with CLOSE_PAIRED (0)
```

- Because the 128-bit secret `S` is transferred optically via the QR code (`s` encoded in URL-safe base64 without padding) and the HMAC binds both `joiner_id` and `host_id` verified against the TLS 1.3 peer certificates, an active network attacker cannot forge `pair.request` or substitute their own `DeviceId`.

### 2. Nearby Discovery and 6-Digit Code Flow

When pairing via mDNS discovery or manual IP without scanning a QR code, both devices execute a commitment-based Short Authentication String (SAS) ceremony:

1. **Commitment Exchange**:
   - Joiner (initiator `A`) generates a 128-bit random nonce `nA` and starts with `pair.commit { device, c: SHA-256(nA) }`.
   - Host (responder `B`) generates a 128-bit random nonce `nB` and replies with `pair.nonce { device, nB }`.
   - Joiner reveals `pair.reveal { nA }`.
   - Host verifies `SHA-256(nA) == commit` in constant time (`subtle::ConstantTimeEq`).
2. **SAS Calculation**: Both sides compute a 6-digit numeric code:
   - `SAS = u32_be(HMAC-SHA256(nA || nB, "nectarlink-sas-v0" || idA || idB)[0..4]) mod 1,000,000` (formatted as 6 zero-padded decimal digits, using the full unsigned 32-bit integer without masking the high bit; for example, a leading big-endian `u32` of `0x8000_0000` (`2,147,483,648`) yields `483648`, not `000000`) (where `idA` is the initiator's 32-byte Ed25519 public key and `idB` is the responder's). The IDs are the ones TLS verified, so a man in the middle, who holds a different key, changes the input on at least one side.
3. **Two-Sided User Confirmation**: Both devices display the 6-digit code and require explicit user approval (`pair.confirm`). Neither side writes the peer to SQLite until `pair.done` completes the two-phase commit.

## Session Authentication (`ALPN_SESSION = "nectarlink/0"`)

Every operational session connects over `ALPN_SESSION` (`"nectarlink/0"`):

1. During the QUIC + TLS 1.3 handshake, `iroh` cryptographically verifies that the remote peer holds the private key for its claimed `EndpointId` (`DeviceId`).
2. Immediately upon connection acceptance (`SessionProtocol::accept` in `node/mod.rs`), the node looks up the remote `DeviceId` in the SQLite `peers` table (`store.is_paired(&peer_id)`).
3. If the `DeviceId` is not present in `peers`, the connection is immediately terminated with application close code `CLOSE_UNPAIRED` (`1`) before any control stream or capability handler is invoked.

## The Share Sheet's Key (`ALPN_SEND = "nectarlink-send/0"`)

Implemented in `core/nectarlink-core/src/send_helper/`, specified in [`send-helper.md`](../protocol/send-helper.md). No release offers it yet.

An iPhone's share sheet is a separate process that can't use the app's key. The app gives a PC a second Ed25519 public key inside its session (`send.helper.set`), for the share sheet to connect with:

- **A door of its own.** `SendProtocol::accept` looks the key up in memory, among these keys only, and closes an unknown one with `CLOSE_UNPAIRED` before anything else, the same way `SessionProtocol` does. `nectarlink/0` and `nectarlink-pair/0` never look at these keys, so one opens no session and no pairing, and a paired device's own key doesn't open this door. A refusal leaves no line in the activity log, so strangers can't fill it. How often anyone may try isn't limited, as for the other two: turning one away costs a handshake and a look in memory.
- **What it may do.** Offer files, put one text on the clipboard, or open one web link, each checked against that device's switches (`files`, `clipboard_receive`, `links`) by the same code as in a session. Recordings and files that would open by themselves are refused. Four streams at a time, ten texts and links a minute, one connection per key. The PC sends nothing but its answers.
- **From where.** Only over a network the PC is on itself, judged as for unlocking (`Shared::is_unlock_local_ip`) and again for every stream: no relay, no tailnet.
- **How it ends.** It's stored beside the pairing and deleted in the same transaction. The key is looked up again for every stream and every 30 seconds, and unpairing, `send.helper.clear`, a newer key or 30 days without the app close the connection, a running transfer included.
- **Which keys.** Never the PC's own ID, a paired device's ID or another device's share key.
- **In logs.** Neither half is ever written. What came this way has `via=share_sheet`.

Someone who takes the secret half out of an unlocked iPhone can, from the PC's own network, add files to its download folder, set its clipboard and open web pages until the key ends. They can read and control nothing.

## The Doorbell and Its Visits (`ALPN_VISIT = "nectarlink-visit/0"`)

Implemented in `core/nectarlink-core/src/doorbell.rs` and `src/node/visit.rs`, specified in [`doorbell.md`](../protocol/doorbell.md). Off until an iPhone's user sets it up for one PC.

- **Over Bluetooth** a PC sends a counter and a tag made with a key the two exchanged in their session, and nothing else. A ring can't be made without the key or played again, and carries no name and nothing of what waits. It tells whoever listens nearby that this PC rang something. The iPhone keeps the key in its Keychain, on that device only.
- **A ring gives nobody anything.** It makes the iPhone connect to its own PC, over the network, with its own key.
- **A door of its own.** `VisitProtocol::accept` closes a key that isn't a paired device's with `CLOSE_UNPAIRED` before anything else, the same way `SessionProtocol` does, and one without a doorbell with `CLOSE_DENIED`. Connection attempts pass the same filter as for sessions.
- **Less than a session.** In a visit the PC takes one question and no other message, stream or datagram (`Shared::visit_takes`). The iPhone takes only what can wait for it, under its own switches. One visit at a time, six a minute, 20 seconds at most, 2 MB each.
- **Looked at again.** The doorbell and the pairing are checked before each item, and ending either closes a visit that's going on.

## Authorization and the `CapabilityMatrix`

Implemented in `core/nectarlink-core/src/features/`. Every paired device has an independent set of 27 per-device feature toggles stored in the `peer_toggles` SQLite table (`DEVICE_TOGGLES`). These local policy settings are distinct from wire capability IDs advertised in `hello.caps` (which describe what a device can technically provide); a device also shares which of its toggles are enabled for a peer via `hello.update.allows`.

### Default-On vs Opt-In Toggles

| Category | Toggle Keys | Default State |
|---|---|---|
| Standard Continuity (17) | `notifications`, `messages`, `calls`, `call_audio`, `contacts`, `clipboard`, `clipboard_receive`, `files`, `links`, `media`, `photos`, `recordings`, `toggles`, `pc_actions`, `mirroring`, `webcam`, `mic` | Enabled (`true`) upon pairing |
| High-Sensitivity / Opt-In (10) | `storage`, `pc_mirror`, `pc_camera`, `remote_input`, `commands`, `remote_files`, `pc_folders`, `unlock`, `backup`, `contacts_backup` | Disabled (`false`) upon pairing; must be explicitly enabled by the user |

### Inbound Enforcement

Before a message or stream reaches a handler, `features::takes_message` and `takes_stream` (`features/roles.rs`) check what kind of device sent it. A phone answers requests for texts, calls, contacts, photos, its screen, camera, microphone, quick settings, media and unlock only from a PC; another phone or tablet shares notifications, clipboard, files, links and, with their switches on, control and storage. A PC takes `pc.power`, `pc.audio.set`, `pc.radio.set`, `media.command`, the Deck and `unlock.linux.v1.from-phone` from a phone only. Whether a peer is a phone or a PC is fixed when it's paired (`Store::update_info`); it's what the peer said then, so both pairing screens show it.

Each service's handler then checks the peer's persisted toggle (`Shared::toggle_on`) before doing anything, and denies the request when it's off or can't be read. `CapabilityMatrix` in `features/mod.rs` works out what each device can offer, for the UI and for what's advertised.

### Relay Restrictions (**Connect over mobile data** / `away_mode`)

When a session is connected over `ConnectionPath::Relay` (**Connect over mobile data** / `away_mode`), `Node` applies additional transport-aware authorization:

- Remote file system browsing and downloads are blocked on relay connections unless the user has enabled **both** the `storage` toggle (on a PC, `pc_folders`) and the opt-in `remote_files` toggle for that peer.
- With **Connect over mobile data** (`away_mode`) off, the relay map is empty and no internet address lookup runs, so nothing is published or relayed. A relay named in an mDNS record, which anything on the network can send, is left out before iroh sees it (`SeenOnLan`). The switch applies while running, both ways (`apply_internet_services`). Turning it off closes non-LAN sessions, removes the relays and lookups, and refuses relay paths. iroh keeps its idle connection to the current home relay until the endpoint closes, so that one connection, carrying nothing, lasts until the next restart.
- What's published while it's on holds only the device's home relay URL, never its IP addresses or its name (`pkarr::published_data`).
- Local means a private, link-local or Tailscale address (`session::is_lan_ip`), or an address inside one of the device's own interface networks (`session::is_on_own_link`), which covers global IPv6 and public IPv4 networks. Prefixes wider than /16 (IPv4) or /48 (IPv6) never count. Pairing links may name such own-network addresses too (`Node::is_pairing_addr`), never one a relay reports.

### Bluetooth Link

Opt-in on both devices (`core/nectarlink-core/src/bluetooth.rs`). The phone listens on an RFCOMM service and the PC dials phones it's bonded with in the system's Bluetooth settings. The link carries the USB tunnel's hello and UDP-over-stream bridge, so the QUIC + TLS 1.3 session and its mutual key check are unchanged. Nothing pairs over it: a Bluetooth bond never stands in for NectarLink's own pairing. Only light message families pass (`bluetooth::allows`), with no streams or datagrams. A cable or a working network path replaces it.

## Runtime Consent Gates

Even when a capability toggle is enabled, sensitive operations require interactive user confirmation:

1. **Reverse PC Screen Mirroring**: When a phone requests to view the PC screen, the desktop app emits `NodeEvent::PcMirrorRequested` and blocks streaming until the user approves the prompt (`set_pc_mirror_session_allowed`). While active, the desktop shows it outside its window too (`sharing_sign`): a notification with **Stop sharing**, a mark on the tray icon and **Stop sharing** in its menu, besides the title bar's pill. Questions queue (`state::Asks`): the first stays, each has a time limit, and an answer names the device and kind it was given for.
2. **Remote Input Control**: Synthesizing mouse and keyboard input on the PC requires the opt-in `remote_input` toggle on the PC. A phone asking while it's off prompts the PC once (`NodeEvent::RemoteInputRequested`). Once on, that device can do anything the user can at the PC; `commands` only keeps a Deck tile from running a shell command by accident.
3. **Phone Storage Browser**: It needs the `storage` toggle on both devices, and Android's own storage permission on the phone: All files access, or the folders you picked.
4. **Input to the Phone**: `mirror.input` for the phone's screen is taken only while that PC is shown the screen, while its pointer is over, or, for text, while **Typing from** shows (`PcInput`). NectarLink's own screens take no taps from a PC, and an answer within 2 s of a PC's own tap doesn't count as the owner's. The exception is a PC with USB debugging access to the phone, which can already do both with `adb shell` (`PcAdbAccess`): it has to hand a one-time code, sent to it over its own session, back through the phone's shell (`adb.prove`, [Elevated over USB](../protocol/elevated-usb.md) §4). That counts for 3 minutes at most, and ends when the cable comes out or debugging is turned on or off.
5. **Phone-as-Webcam and Phone as microphone (`mic`)**: Starting either from the PC needs a tap on the phone, except for a PC chosen under **Start the camera and microphone without asking** (`Elevated`, off by default). The phone can stop them at any time.
6. **LocalSend Incoming Files**: Unauthenticated LAN LocalSend peers never bypass pairing; every incoming LocalSend offer enters `TransferState::Requested` and waits for explicit user acceptance before writing files to the Downloads directory.

## File System and Path Traversal Protections

- **Incoming Transfers (`core/nectarlink-core/src/transfer/`)**: `is_valid_file_name` and `is_valid_folder` (`nectarlink-protocol`'s `messages/file_bodies.rs`) reject separators in names, control characters, `.` and `..`. `safe_file_name` keeps only the last path component, and `storable_name` removes what Windows treats specially (`<>:"|?*`, trailing dots and spaces, reserved device names), segment by segment, so writes stay inside the download folder.
- **Storage Browser (`android/app/.../storage/PhoneStorage.kt`)**: Resolves every requested path canonically and checks it's inside the storage root and outside the blocked folders, so symlinks can't escape. `/data`, `Android/data`, `Android/obb` and NectarLink's own folders are never exposed.

## Automatic Updates and Release Verification

Implemented in `desktop/app/src/updater/` (`feed.rs`, `update_relay.rs`, `win/http.rs`, `linux/http.rs`), `desktop/installer/nectarlink.nsi` (the task's definition) and `android/app/src/main/kotlin/app/nectarlink/android/update/AppUpdater.kt`.

- **Endpoint**: Both apps read their channel's signed feed, `https://raw.githubusercontent.com/thtbee/nectarlink/channels/<stable|nightly>.sig.json`, written by the release and nightly workflows, with a conditional request (`If-None-Match`). There's no other source: they don't fall back to the GitHub Releases API, which would get around the signature. 0.1.6 and older read the unsigned `<channel>.json` beside it, and fell back to the API. Over HTTPS with the OS TLS stack (`WinHTTP`, `curl` on Linux, `HttpURLConnection`). Only `https://` URLs are fetched, redirects stay on HTTPS, and responses are size-capped while they are read. No device identifiers or telemetry are sent.
- **Signatures** (`core/nectarlink-feed-signature`): the signed feed is one file holding the feed's exact text and two signatures over it (with a fixed context string and the key's name): Ed25519 and ML-DSA-65 (FIPS 204), both from aws-lc. Both must hold against a public key built into the app, so forging one takes breaking both: Ed25519 today, ML-DSA-65 against a quantum computer. Feed and signatures travel together, so a cache can't pair a new feed with an old signature. The private key is a secret of the `feed-signing` environment (`FEED_SIGNING_KEY`), which only jobs on `main` or a release tag can use and which waits for a maintainer's approval. Only the nightly and channels workflows use it, and only in the step that signs. Channels signs only sums the release workflow attested for that tag (GitHub build provenance), so files swapped into a release afterwards are never signed (0.1.6, made before attestations, is pinned to the exact sums file it was published with); the nightly workflow signs the sums it just made itself. the signing tool is built in an earlier step without it, so no build script ever sees it. The tool refuses a key the apps don't have pinned and opens what it wrote before it's published.
- **Keys and replacing them**: two keys are pinned. The workflows sign with the first; the second is a backup whose secret is only kept offline. If the first is lost, the environment's secret moves to the backup and installed apps keep accepting feeds without an app update; a later release then pins a new backup and drops the old key. A leak is worse: there's no revocation list, so the leaked key stays trusted by every install until it updates to a release that drops it, and whoever holds it can sign a feed for a newer version with files of their choosing, though only from this repository's releases. That release ships first, signed with the backup. A key the apps no longer pin can't sign anything they accept, and Android opens its saved copy of the feed again on every check, so a dropped key doesn't live on there either. Losing both secrets would leave installed apps unable to take a new feed until they're updated by hand.
- **Feeds**: a feed is accepted only with schema 1, the channel it was fetched for, and a version of that channel (a stable feed lists releases only, a nightly one nightlies only). Its files are kept only when their address starts with `https://github.com/thtbee/nectarlink/releases/download/`, their name is a plain file name, and they carry a 64-digit SHA-256; the download is rejected unless it matches. So a feed can't point an updater anywhere but this repository's own release files, and without the signing key nobody can change which files and hashes it lists, not even someone who can change the repository's releases or branches.
- **Old feeds served again** (0.1.7): each feed says when it was written, inside what's signed: `signed_at` and `seq` (both the publish time in Unix seconds, so `seq` only grows from one feed of a channel to the next and no workflow keeps a counter). Both apps remember the highest `seq` they took for each channel (the PC app in `feed-seq.json` in its data folder, Android in its update settings) and refuse a feed with a lower one, so someone who controls the connection or the `channels` branch can't hand an install an older signed feed than one it already read. A feed signed more than 180 days ago (Stable) or 60 days ago (Nightly) reads as "no update known", with a line in the log, never as an error: a stable feed can sit for months, and running the channels workflow again signs it afresh. A feed without these fields (signed before them) is read as before, and 0.1.6 and older ignore them. The signing tool refuses a feed without a current `seq` and `signed_at`. The Windows update task and the elevated update keep the highest `seq` in memory only, since they have no data folder of their own; they install nothing older than what runs anyway, and the app beside them keeps it.
- **What signatures don't stop**: someone who controls the connection can still serve no feed, or the newest signed one for as long as it's within its age limit, and an install that has never read a feed (a new one, or one whose settings were cleared) takes any feed that's signed and fresh enough. Neither can install anything older than what runs: both apps only take a build newer than their own, and the PC app won't put a phone app older than itself on a phone. They can hold an install back on the build it has, or move one up to an intermediate release that was signed and published but later replaced. A failed check is shown as one, never as "up to date", and Android says when a feed's signature didn't hold.
- **Hints between devices** (`event.update`): a paired device may tell another that a build is out, so a phone needn't poll. A hint only starts a check of the receiver's own feed (at most every few minutes); a hint never names a file or hash, so a compromised peer can't make a device install anything it wouldn't have found itself.
- **What is accepted**: a build newer than the running one on the install's channel (Stable: releases; Nightly: nightlies and releases), with an installer named `Nectarlink-*-x64-setup.exe` (Windows, a plain file name) or, on Android, `Nectarlink-*-android-<abi>.apk` for the phone's processor or else `Nectarlink-*-android.apk`, and its SHA-256 from the signed feed. The download is rejected unless its SHA-256 matches. Android additionally refuses an APK not signed with the app's own key.
- **Windows, installing without a prompt**: the app is installed per machine, so installing needs administrator rights. The installer registers the scheduled task **Nectarlink Update**, which runs `nectarlink-desktop.exe --update-service` as SYSTEM. Its security descriptor gives SYSTEM and Administrators full control and authenticated users read and execute only, so a signed-in user can start it but not change what it runs. The task takes no arguments from the user: it fetches the feed itself and applies the checks above. It reads one file a user can write, `%ProgramData%\Nectarlink\update-channel`, which only chooses between this repository's own release and nightly feeds; anything but `stable` or `nightly` is ignored. **Install updates automatically** is kept per account: an account that turns it off adds a marker key named `off-<16 hex digits>` under `HKLM\Software\Nectarlink\UpdateOff`. The installer creates that key owned by Administrators; users may only read it and add subkeys, each marker is owned by the account that made it and only that account, SYSTEM and administrators have rights on it, and the parent grants no delete-child right, so one account can't lift another's "off". While any marker exists the task installs nothing and logs why, and **Update** asks for an administrator instead. If the key is missing, or its owner or access list isn't the one the installer set, the task also installs nothing. An `off` left in the old `update-auto` file from 0.1.6 is still honoured until someone changes the setting. When the user clicks **Update**, the app first downloads the installer itself (resumable, with progress) into `%ProgramData%\Nectarlink\updates` and checks it against the sums. The task copies that file into a new randomly named folder in `C:\Windows\SystemTemp` (writable only by SYSTEM and administrators) and checks the copy against the sums it fetched itself, so a file planted in the shared folder can only ever be the official installer. When there is no matching file, it downloads the installer into that folder itself. If the shared folder can't be used at all, the app starts the task (or the elevated update) without a download, and that fetches the installer itself. Users may add files to the folder but not delete it, and setup keeps a file of its own in it. The task then runs the installer with `/S` and logs to `update.log` in the install folder. The worst a user can do by starting it, or by changing either file, is install the newest official release or nightly early, or keep the task from installing one.
- **Windows, a folder outside Program Files** (`win/install_dir.rs`): the task, and the installer closing the old copy, run `nectarlink-desktop.exe` from the install folder with full rights, so they only do so where nobody else can swap it. Setup creates the install folder, and any folder above it that's missing, one level at a time, each with its final permissions from the moment it exists, like Program Files (owner Administrators; SYSTEM and Administrators full control, Users and app packages read and execute). It never takes over a folder that's already there: an empty one is removed and made anew, and one that has files in it or can't be removed is refused. An update that finds the folder inheriting from the one above empties it and makes it anew too; if something still has it open, the next update tries again, and if that can't either, updates ask for an administrator until one could. A folder above that a normal user can rename would still let them put a folder of the same name in its place, so the setup window reads the owner and permissions of every existing folder up to the drive's root. When none can be deleted, renamed or re-permissioned by anyone but SYSTEM, Administrators or TrustedInstaller, the installer gets `/ADMINONLY=1` and registers the task; otherwise there's no task, the installer doesn't run the old copy (it ends it with `taskkill`), and updates use the UAC prompt. The result is kept in `HKLM\Software\Nectarlink\AdminOnlyFolder` for later updates (`2`: the folder couldn't be made anew twice). Only USB, network and non-NTFS/ReFS drives are refused outright.
- **Windows, when**: with **Install updates automatically** on, the app starts the task once nobody has used the PC for 10 minutes and nothing would be interrupted (mirroring, an app window, a transfer, a call, screen sharing, the webcam). It first starts a hidden relauncher, which reopens the app once the new version's `DisplayVersion` is in the uninstall key and the installer has exited, then quits. Without the task (copies installed before it existed) **Update** runs the installer with the usual UAC prompt.
- **Android**: with **Install updates automatically** on, the connection service checks in the background at most once a day (hourly on Nightly), downloads over a network that isn't metered, waits until NectarLink isn't on screen or carrying anything, and installs through `PackageInstaller` with `USER_ACTION_NOT_REQUIRED` (Android 12+, `UPDATE_PACKAGES_WITHOUT_USER_ACTION`). Android skips the prompt only when NectarLink installed the current version itself; otherwise the user confirms from a notification.
- **Opt-out**: **Check for updates** and **Install updates automatically** in Settings on both apps. With checks off, nothing is fetched.
- **Linux**: an install only takes its own kind of file (a `.deb` for a `.deb` install, and so on), checked against the same feed and hashes.
- **Not yet**: Windows binaries are not code-signed (Authenticode), so trust rests on HTTPS to GitHub and the release's checksums.

## Localhost HTTP API Isolation

Implemented in `desktop/app/src/local_api/`.

- **Default State**: Disabled (`local_api_enabled: false`).
- **Network Binding**: Binds strictly to `127.0.0.1:53320` (`DEFAULT_API_PORT`), never `0.0.0.0`.
- **Token Authentication**: Generates a 32-byte (64-hex-char) random token from the system CSPRNG (`secure_random`: WinRT `CryptographicBuffer` falling back to CNG `BCryptGenRandom` on Windows, `/dev/urandom` on Linux; the API stays off if none answers) stored in `<data_dir>/api-token.json`. Every request must supply `Authorization: Bearer <token>`, checked using a constant-time byte comparison (`constant_time_eq`).
- **Browser Drive-By Defense**: Any request with an `Origin` header gets `403 Forbidden` before routing, and a page can't send the `Authorization` header without the token anyway.
