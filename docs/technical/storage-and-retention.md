# Storage and Retention

NectarLink persists all relational state in an embedded SQLite database (`nectarlink.db`) managed by `core/nectarlink-core/src/store/` (tables and migrations in `store/schema.rs`), supplemented by a `KeyProtector`-encrypted clipboard vault (`core/nectarlink-core/src/clipboard_history/`) and bounded desktop notification state files (`desktop/app/src/notification_store.rs`).

## Data Directory Layout

- **Windows**: `%LOCALAPPDATA%\Nectarlink`
- **Linux**: `~/.local/share/Nectarlink`
- **macOS**: `~/Library/Application Support/Nectarlink`
- Any other folder with `--data-dir`
- **Android (`context.filesDir`)**

```text
<data_dir>/
├── ran-well                      The version whose window or tray icon was there, for the updater (Windows)
├── update-watch.json             How often a new version failed to start, until it ran properly once (Windows)
├── update-waiting.json           Since when an update has waited for a quiet moment (Windows)
├── trial/                        A copy of the database and settings while a new version is tried, removed right after (Windows)
├── identity.key                  Ed25519 secret key (NLK1 header + DPAPI/Keystore ciphertext)
├── nectarlink.db                 SQLite database (WAL mode, schema v18)
├── nectarlink.db.v<n>            The database before its last upgrade, from schema n, without chats from apps (30 days)
├── nectarlink.db.damaged-<time>  A database that couldn't be read, set aside for a new one (30 days)
├── nectarlink.db.newer-<time>    A newer version's database, set aside when an older version went back to its copy (30 days)
├── clipboard_history.enc         KeyProtector-encrypted clipboard index (NLCB\x01 header)
├── clipboard_history.choices.json What's chosen for the clipboard history (on or off, Incognito, limits), not sealed
├── clipboard_images/
│   └── <clip_id>.enc             KeyProtector-encrypted PNG/image payloads (NLCI\x01 header)
├── incoming/
│   └── <peer_id>/<transfer_id>/  In-flight .part files for resumable transfers
├── queue_staging/
│   └── <queue_id>/               Copies of shared Android files (open FDs) that have to wait
├── notification-rules.json       Per-app notification mute/banner rules (desktop)
├── fuse-stage/                   Linux: files being written to a phone's folder; what a run leaves is saved at the next start (desktop)
├── Unsaved files/                Linux: files that never reached a phone, when the folder for received files can't take them (desktop)
├── keyring.json                  Linux: moving the key into the keyring or out of it, until it's done (desktop)
├── notifications.key             AES-256-GCM key for the two below, sealed by the KeyProtector (desktop)
├── notification-history.enc      Dismissed notifications, 1 to 30 days, sealed (desktop)
├── notification-cleared.enc      Keys of notifications cleared here, sealed (desktop)
├── conversations.key             AES-256-GCM key for the two below, sealed by the KeyProtector (desktop)
├── messages-local.enc            Conversations archived, deleted or marked unread here, sealed (desktop)
├── badges.enc                    Notifications, texts and missed calls that were looked at, sealed (desktop)
├── agents/agents.db              AI agents, and what they and the local API's tools did; what a call was about is sealed (desktop)
├── agents/activity.key           AES-256-GCM key for that, sealed by the KeyProtector (desktop)
├── texts-backup/<phone id>.db    Texts and calls backup, each row sealed (desktop, opt-in)
├── contacts-backup/<phone id>.json  Where a contacts backup's files are; no contact in it (desktop, opt-in)
├── desktop-settings.json         The app's settings, with those of a newer version, 200 and 64 KiB at most (desktop)
├── desktop-settings.last.json    The same as last saved, for when that file is damaged or gone (desktop)
├── desktop-settings.old-<day>.json  A settings file with something in it that couldn't be read, 10 at most (desktop)
└── api-token.json                256-bit Bearer token for opt-in localhost HTTP API (desktop)
```

## SQLite Schema (v18)

Configured in `Store::open` (`core/nectarlink-core/src/store/mod.rs`) with `PRAGMA journal_mode = WAL`, `PRAGMA synchronous = NORMAL`, `PRAGMA busy_timeout = 5000`, `PRAGMA journal_size_limit = 1048576`, `PRAGMA temp_store = MEMORY`, `PRAGMA foreign_keys = ON`, `PRAGMA secure_delete = ON`, and `PRAGMA user_version = 18` (`MIGRATIONS.len()` in `store/schema.rs`). The database contains 12 application tables: 8 use SQLite `STRICT` typing (`peers`, `peer_toggles`, `timeline`, `meta`, `unlock_vault`, `unlock_forget_pending`, `finished_transfers`, `chat_pictures`) and 4 do not (`chat_threads`, `chat_messages`, `send_queue`, `cancelled_transfers`):

| Table | `STRICT` | Primary Key | Purpose | Retention & Bounding Policy |
|---|---|---|---|---|
| `peers` | Yes | `id BLOB` | Paired devices (32-byte Ed25519 `id`, `name`, `kind`, `os`, `os_ver`, `model`, `accent`, `paired_at`, `last_seen`, `last_addrs`, `caps`, `power`, `wake_info`, `screen`, `install_id`) | Removed immediately upon `unpair` (`ON DELETE CASCADE` cleans child rows in `peer_toggles`, `unlock_vault`, and `unlock_forget_pending`) |
| `peer_toggles` | Yes | `(peer, toggle)` | Per-device capability toggle overrides (`peer BLOB`, `toggle TEXT`, `enabled INTEGER`) | Cascade-deleted when parent `peers` row is removed |
| `timeline` | Yes | `id INTEGER` | Unified cross-device activity log (`kind`, `device_id BLOB`, `device_name`, `incoming`, `timestamp`, `title`, `detail`, `target`, `size_bytes`, `duration_secs`, `ref_id`) | Indexed by `(timestamp DESC, id DESC)`; supports substring filtering (`search_timeline`) and clear actions |
| `meta` | Yes | `key TEXT` | Local device name (`device_name`) and global key-value settings | Permanent per installation |
| `chat_threads` | No | `(peer, thread_id)` | Unified `MessagingStyle` notification conversations (`app`, `app_name`, `notification_key`, `reply_action_id`, `title`, `is_group`, `snippet`, `last_sender`, `updated_ms`, `unread`, `active`, `avatar`, `app_icon`) | Pruned after 90 days (`CHAT_RETENTION_MS`) and capped at `MAX_CHAT_THREADS_PER_PEER = 200` |
| `chat_messages` | No | `id INTEGER` | Individual messages within `chat_threads` (`peer`, `thread_id`, `sender`, `text`, `time_ms`, `self_sent`, `avatar`, `deleted`) | Capped at `MAX_CHAT_MESSAGES_PER_THREAD = 200` per thread, pruned with parent thread; `deleted` hides user-deleted rows so repeated notifications do not re-add them |
| `send_queue` | No | `id TEXT` | Persistent bidirectional FIFO outbound delivery queue (`seq`, `peer_id`, `kind`, `status`, `created_at`, `expires_at`, `next_retry_ms`, `attempts`, `title`, `detail`, `payload_json`, `payload_blob`, `bytes_total`, `bytes_done`, `files_total`, `files_done`, `error_msg`, `staged_bytes`) | Active items capped at `200` items / `10 GiB` of `staged_bytes`; terminal history pruned at `100` rows (`MAX_QUEUE_HISTORY_ITEMS`) |
| `unlock_vault` | Yes | `(peer, user)` | Sealed Windows unlock password and phone-wrapped key per paired phone and Windows user (`nonce`, `sealed`, `wrapped`, `enrolled_at`; ADR 0009) | Cascade-deleted on unpair or removed when unlock enrollment is forgotten |
| `unlock_forget_pending` | Yes | `id INTEGER` | Pending unlock-key forget notifications (`peer`, `kind`, `user`, unique on `(peer, kind, user)`) queued while the peer is offline and delivered on next connect | Cascade-deleted on unpair; each row is removed once delivered |
| `cancelled_transfers` | No | `(peer_id, transfer_id)` | Transfer IDs cancelled by either side (`cancelled_at`, `notify_peer`), so a lost `files.cancel` or a late `files.offer` never restarts a cancelled transfer after a reconnect or restart; `notify_peer = 1` marks local cancels still to be sent to the peer | Pruned at startup after 30 days (`CANCELLED_TRANSFER_RETENTION_SECS`) and capped at the newest 4,096 rows; deleted with the device on unpair |
| `finished_transfers` | Yes | `(peer_id, transfer_id)` | Transfer IDs this device has saved (`finished_at`), so a sender whose confirmation got lost is told it's done instead of sending it all again | Kept for longer than a sender's queue tries, and capped per device; deleted with the device on unpair |
| `chat_pictures` | Yes | `id BLOB` | Each sender's picture once (`id` is its BLAKE3 hash, `data`); `chat_messages.avatar` holds the ID | Removed once no message shows it |

### Schema Migrations (`migrate`)

`Store::open` checks `PRAGMA user_version`. A database of a newer schema (`user_version > MIGRATIONS.len()`) is used as it is when its `readable_from` says so, and otherwise the copy is put back (see below). An older one gets every pending migration in `MIGRATIONS` (`v1` → `v18`) in one transaction, which also sets `PRAGMA user_version`, so an upgrade that's cut off leaves the database as it was:

- **v1**: `peers` (`STRICT`).
- **v2**: `peers.caps`, `peers.power`, and `peer_toggles` (`STRICT`).
- **v3**: `peers.wake_info` (Wake-on-LAN adapter MAC and broadcast addresses).
- **v4**: `peers.screen` (measured front-screen geometry).
- **v5**: `timeline` (`STRICT`) and `meta` (`STRICT`).
- **v6**: `chat_threads` and `chat_messages`.
- **v7**: `send_queue`.
- **v8**: `peers.install_id`: the install ID the other device gave this one (from 0.1.7 made for this device alone, from a secret it keeps; before that, one salted hash of its Android ID or Windows machine GUID for every peer; protocol §9.6), used only to replace the old entry when the same device is paired again (`cleanup_peers` merges by install ID and device kind, never by name). Two accounts on one computer share its install ID, so from 0.1.8 `cleanup_peers` also compares the account ID each one told this device, kept in `meta` as `account:<peer>` until it's unpaired. Two computers with a copy of one Windows share both, so from 0.1.9 it compares the computer ID too (`computer:<peer>`).
- **v9**: `unlock_vault` (`STRICT`, ADR 0009).
- **v10**: `chat_messages.deleted` (keeps rows deleted on the PC hidden so repeated notifications do not bring them back).
- **v11**: `send_queue.staged_bytes` (counts only bytes NectarLink holds copies of toward the 10 GiB cap, backfilling existing active/history file rows).
- **v12**: `unlock_forget_pending` (`STRICT`, queues Windows/Linux unlock key forgets for offline peers).
- **v13**: `cancelled_transfers` (keeps cancelled transfer IDs across restarts and reconnects, with the cancels still to be sent).
- **v14**: `peers.install_id` cleared for pairings from before 0.1.7, whose IDs were the same for every peer.
- **v15**: `chat_threads.conversation_id` and `chat_threads.ordinal` (which chat a thread is, beyond its name).
- **v16**: `finished_transfers` (`STRICT`).
- **v17**: `chat_pictures` (`STRICT`); `chat_messages.avatar` becomes the picture's ID.
- **v18**: `chat_threads.sealed_id`; `thread_id` is a keyed hash in a chat that has one.

### Copies and Damage (`store/copies.rs`)

- **Before an upgrade** the database is copied to `nectarlink.db.v<n>` (`VACUUM INTO` another name, flushed, then renamed). Chats from other apps are left out, since they're sealed only from v18 on. One copy is kept, for 30 days, and it goes with **Clear everything** and when a device is unpaired. When there's no room for it, the upgrade goes on without.
- **A damaged database** (`SQLITE_CORRUPT` or `SQLITE_NOTADB` while opening it; `peers`, `peer_toggles` and `meta` are read through then) is replaced by a new one, made from the first of these that works: those three tables of the damaged one, all or none, and its Timeline if it reads; the copy; nothing. Unlocking with a phone is never brought back. The new one is made whole as `nectarlink.db.restoring`, renamed to `nectarlink.db.restored`, the damaged one and its log are moved to `nectarlink.db.damaged-<time>`, and it takes its place. A start that finds `nectarlink.db.restored` goes on from there. `Node::take_restored_storage` tells the app once.
- **Going back to an older version.** `meta` has `readable_from`: the oldest schema whose app can use the database (from 0.1.9). A migration that only adds tables, or columns with a default, is listed in `ONLY_ADDS` (`store/schema.rs`) and doesn't raise it, so the older app uses the database as it is and nothing is lost. After any other migration the older app makes a new database from `nectarlink.db.v<n>`, sets the newer one aside whole as `nectarlink.db.newer-<time>`, and tells the user once. It takes over from the newer one what must not be undone: devices unpaired since are removed, a switch that's off in either stays off, an unlock enrollment has to be the same in both, and `finished_transfers`, `cancelled_transfers` and the IDs of received notes come along. Sends and chat notes that waited are kept only if the newer one still has them, and come back as failed, for the user to send again. If the newer database can't be read, every device's permissions are off until the user turns them on again, and unlocking is set up again by hand. Without a copy it's refused, as before. `data_fit` tells an updater which of these it would be, changing nothing. AI agents' permissions aren't in the database, so they stay as they are.
- **Other files:** one whose format changes so that the version before can't read it gets a new name. The old file stays for 30 days, for that version.
- Any other error (locked, disk full) leaves the file alone and ends the start, as before.

### Starting Empty (`NodeConfig::start_empty`)

What the user wants gone at each start (`StartEmpty`: `clipboard`, `transfers`, `chats`, `timeline`) is deleted in `Node::start`, after the database and the clipboard history are open and before anything can read them, connect or raise an event. The deletes in the database are one transaction (`Store::start_empty`), so a crash leaves them for the next start.

- **transfers**: `timeline` rows of kind `file`. **timeline**: every other row that isn't a chat's note. **chats**: notes with `target = ''` (sent or received) and all of `chat_threads`, `chat_messages` and `chat_pictures`. A note that waits, is on its way or failed stays, and nothing is owed to the other device.
- **clipboard**: unpinned clips, with their `timeline` rows. When the key store is locked they go as soon as the index can be read (`ClipboardHistoryStore::start_empty`).
- **notifications**, on the PC only and by the app itself: `notification_store::start_empty_at` removes `notification-history.enc`, a plain one from 0.1.7 and copies set aside, before the core starts. Nothing in it has to stay, so it isn't opened and a locked key store doesn't matter. A file that can't be removed isn't read, and is tried again before each save. `notification-cleared.enc` stays, or what was cleared here would come back.
- With **chats**, the PC also drops the chats that were archived or marked unread from `messages-local.enc`. Which ones were deleted stays, without their names, or an old notification would bring them back. The marks on texts and `badges.enc` stay too: the phone still has those.
- `send_queue`, `cancelled_transfers`, `finished_transfers`, peers and `meta` aren't touched, nor is the copy from before an upgrade.
- The PC passes it once per process. Android's core also stops in the background and starts again in the same process, so `EmptyStart` passes it only in the first start of a process and the first after **Quit**.

## Unified Conversations (`chat_threads` & `chat_messages`)

When an Android notification uses `Notification.MessagingStyle` (such as WhatsApp, Signal, Telegram, Messages, Discord, or Slack), `NotificationReader.kt` extracts the conversation metadata, participant messages, and `RemoteInput` reply capability.

- `Store::upsert_chat_from_notification` upserts the thread header in `chat_threads` and deduplicates message turns in `chat_messages` by `(peer, thread_id, msg_key)`.
- When the user replies from the desktop **Messages** page (`chat.send`), the outgoing reply is appended with `is_self = 1` and routed to the Android `RemoteInput` pending intent.
- Automatic maintenance (`prune_chat_tables`) enforces:
  - **Age limit**: `CHAT_RETENTION_MS = 90 * 86_400 * 1,000` (90 days).
  - **Thread cap**: `MAX_CHAT_THREADS_PER_PEER = 200` most recent threads per device.
  - **Message cap**: `MAX_CHAT_MESSAGES_PER_THREAD = 200` most recent messages per thread.
- **At rest (`store/chat_seal.rs`):** titles, snippets, senders, texts, notification keys, the phone's chat IDs, `avatar` and `chat_pictures.data` are blobs of `\0NLS1 ||` what `DataKey` seals with the database's key (`send_queue.key`, the send queue's too). A chat's ID has its name in it, so `thread_id` is `t:` and 128 bits of a BLAKE3 hash keyed from the device key, and `sealed_id` has the ID. The store takes and gives the IDs it always had. Plain: `peer`, `app`, `app_name`, `app_icon`, times, counts, flags, row IDs, a reply action's ID, and `deleted:<hash>` of deleted messages.
- **Compared in the app, not in SQL:** finding a chat by its name or notification opens the chats of that phone (200 at most), and finding a repeated message the 50 newest of its chat and those of the same moment. Search in Messages goes through the list that's loaded already, so it never asks the database.
- **Chats from before** are sealed after a start in the background (`Store::seal_chats_step`): a chat with all its messages, or 16 pictures, in one transaction, 20 ms apart. `sealed_id IS NULL` marks what's left, so it can be cut off anywhere. A chat something new comes in for is sealed right then. The last step rewrites the file (`VACUUM`) and empties the log, once.
- **A key that's gone:** rows that don't open are left out of the lists and age out. **Start with a new key** removes them with the queue's.

## Desktop Notification History (`desktop/app/src/notification_store.rs`)

In addition to SQLite conversation threads, the desktop app maintains fast JSON-backed stores for live toast rules and recent notifications:

- `notification-rules.json`: Stores `Rules { history: bool, apps: BTreeMap<String, AppEntry> }` where each `AppEntry` maps `<package_name>` to `AppRule` (`Show`, `Quiet`, or `Hidden`). Fields of a newer version stay in an entry.
- `notification-history.enc`: JSON sealed with `DataKey` (`core/nectarlink-core/src/data_key.rs`). Dismissed notifications for 1, 3, 7 or 30 days as chosen (1 by default), at most `HISTORY_PER_DAY = 300` a day and `MAX_HISTORY_EVER = 3000` in all (`desktop/app/src/state/history.rs`). Up to `MAX_NOTIFICATIONS = 200` current notifications are held in memory.
- `notification-cleared.enc`: The device, key and post time of each notification cleared here, sealed the same way: a key can name a chat or a phone number.
- **Taking over from 0.1.7:** a plain `notification-history.json` or `notification-cleared.json` is joined to the sealed list, which is written, flushed, read back and compared before the plain file goes. If the PC stops anywhere in between, both are there at the next start and the same notification counts once.
- **A list that won't open:** it's left alone and nothing is saved over it until the key store has opened `identity.key` in the same run. Only then is it known to be another account's or damaged, not locked, and the list and `notifications.key` are renamed to `.bad`, kept for 31 days, and a new list starts. **Clear** removes those too.
- `messages-local.enc` and `badges.enc` (`desktop/app/src/conversation_marks.rs`) are kept the same way, with a key of their own, `conversations.key`, so clearing one never costs the other. A chat's ID has its name in it: a deleted chat is kept under a hash of the ID, and `badges.enc` names no chats. A plain `messages-local.json` or `badges.json` of 0.1.8 is taken over as above, each time there is one. **Clear everything** removes both, with every copy.
- `cache/images/<hash>.pic`: Pictures in notifications, sealed with a key made at each start and never written down. All go at the start and when quitting. `cache/pictures-shown/` has the plain copies a system pop-up or another app is showing, and `cache/images/chat-avatar-*` those of the chats listed; they go at the start and when quitting too.

## Persistent Bidirectional Send Queue (`send_queue`)

Implemented across `core/nectarlink-core/src/store/queue.rs`, `core/nectarlink-core/src/node/queue.rs`, and `core/nectarlink-core/src/transfer/`.

Whenever a user sends files, folders, links, clipboard payloads, voice recordings, handoff documents, task alerts, or camera requests while the target device is offline (or when the connection drops before the request goes out, or mid-operation for at-least-once items), NectarLink enqueues the action into `send_queue` and delivers it automatically when a session is established. Links are at-most-once: a link that already went out on the wire before its answer was lost is neither queued nor retried, so it never opens twice.

### Queue Item Kinds and Default TTLs (`QueueKind`)

| `QueueKind` | Wire Value | Default TTL | Description |
|---|---|---|---|
| `QueueKind::Files` | `"files"` | 7 days (`604,800,000 ms`) | One or more files (`QueuePayload::Files`) |
| `QueueKind::Folder` | `"folder"` | 7 days (`604,800,000 ms`) | Directory tree with relative paths (`QueuePayload::Files { is_folder: true }`) |
| `QueueKind::HandoffDocument` | `"handoff_document"` | 7 days (`604,800,000 ms`) | Document file + reading position (`page`, `scroll_y`) |
| `QueueKind::Recording` | `"recording"` | 7 days (`604,800,000 ms`) | Voice or audio recording file |
| `QueueKind::Clipboard` | `"clipboard"` | 24 hours (`86,400,000 ms`) | Text clipboard payload (`QueuePayload::ClipboardText`) |
| `QueueKind::ClipboardImage` | `"clipboard_image"` | 24 hours (`86,400,000 ms`) | Image clipboard payload (`QueuePayload::ClipboardImage`) |
| `QueueKind::Link` | `"link"` | 24 hours (`86,400,000 ms`) | URL + optional title (`QueuePayload::Link`) |
| `QueueKind::TaskNotify` | `"task_notify"` | 24 hours (`86,400,000 ms`) | Long-running command/task completion alert (`QueuePayload::TaskNotify`) |
| `QueueKind::CameraRequest` | `"camera_request"` | 2 minutes (`120,000 ms`) | Interactive remote camera capture request (`QueuePayload::CameraRequest`) |

For a device that sleeps (`presence.sleeps`, an iPhone) files, folders, documents, recordings and links wait 14 days (`1,209,600,000 ms`, `QueueKind::ttl_ms_for`); the other kinds wait as long as for any device. Such a device may not be opened for all that time, so what runs out is also said, once, with `NodeEvent::QueueDropped`. It runs out while the app is closed too: that is said to the first who listens to the node's events after the start.

### Queue States (`QueueStatus`)

```text
           enqueue_item()
                 │
                 ▼
            [ waiting ] ◄─────────────── retry_send_queue_item()
             │       │                   or reset_interrupted_sending()
  TTL passed │       │ peer online &
             │       │ next_retry_ms <= now
             │       ▼
             │  [ sending ]
             │   │       │
             │   │ ok    │ transport drop / integrity error / max attempts
             │   ▼       ▼
             │ (deleted) [ failed ]
             ▼
         [ expired ]
```

- Successfully delivered items are deleted from `send_queue` (`complete_send_queue_item`) and recorded in `timeline` as completed transfers.
- Failed or expired items remain visible in the UI (`failed` / `expired`) so the user can inspect the error reason, click **Retry**, or remove them; completed/failed/expired history is capped at `MAX_QUEUE_HISTORY_ITEMS = 100`.

### Ordering, Replacement, and Capacity Guarantees

1. **Strict Per-Peer FIFO Sequencing**: Every item receives a monotonically increasing `seq` number (`idx_send_queue_peer_fifo` on `(peer, status, seq ASC)`). Items for a given peer are drained strictly in `seq` order, while queues for different peers drain independently in parallel.
2. **In-Place Clipboard Replacement**: If a peer already has a `waiting` item with `kind IN ('clipboard', 'clipboard_image')`, copying a new text or image clip replaces the existing row in place and preserves its `seq` slot instead of piling up stale clipboard states. Previously staged temporary clipboard image files are cleaned up before replacement.
3. **Capacity Limits**:
   - Maximum active (`waiting` + `sending`) items across the queue: `MAX_QUEUE_ACTIVE_ITEMS = 200`.
   - Maximum active file bytes across the queue: `MAX_QUEUE_ACTIVE_BYTES = 10 GiB` (`10 * 1024 * 1024 * 1024` bytes).
   - Maximum queued clipboard image size: `MAX_QUEUE_CLIPBOARD_IMAGE_BYTES = 50 MiB` in `store/queue.rs` (`clip::MAX_IMAGE_BYTES = 32 MiB` on the wire).
4. **Pre-Send File Integrity Verification (`QueuedFileSpec::verify_integrity`)**: When a file is enqueued, `Store` records its `size` and last-modified timestamp (`mtime_ms`). Immediately before opening the QUIC stream, `verify_integrity` re-stats the path; if the file was deleted, truncated, or modified after queueing, the item transitions to `QueueStatus::Failed` with a descriptive error rather than streaming corrupt or unintended data.
5. **Ephemeral File Descriptor Staging (`stage_file_for_queue`)**: On Android, files shared from `content://` URIs may be backed by transient `ContentResolver` file descriptors that close when the share activity finishes. With the PC connected and no other file on its way to it, they're sent straight from the open descriptor (`OpenSources` in `transfer/open.rs`). When they have to wait (PC not connected, other files ahead, connection dropped, paused), and for a source that can't be read twice such as a pipe, `Node` copies them into `<data_dir>/queue_staging/<queue_id>/<idx>_<sanitized_name>` (`staged: true`) and deletes that directory (`cleanup_staging_id`) as soon as the item completes, is canceled, or is pruned. An item whose descriptor went with the app's last run before there was a copy fails at the next start with `TransferFailure::ShareAgain`; one that can't be copied for lack of space fails with `NoSpaceToWait` when the peer isn't back within a minute.
6. **Crash Recovery and Zero-Polling Coordinator**:
   - On startup, `Store::reset_interrupted_sending` resets any item left in `'sending'` state by a previous process crash back to `'waiting'` (`next_retry_ms = 0`).
   - The background queue coordinator (`node/queue.rs`) never busy-polls SQLite: it computes the exact next wakeup deadline (`Store::next_queue_wake_ms`) across pending retry timers and TTL expirations, and awaits `std::future::pending()` when the queue is empty until woken by `queue_notify` (triggered on enqueue, retry, or peer session connection).
7. **At-Most-Once Link Delivery**: Links only enter `send_queue` when they certainly never went out (the peer is offline, or the session closed before the `link.open` request was written). Once a `link.open` request goes out on the wire, directly or when draining `send_queue`, a lost answer fails the direct call, or marks the queued row `'failed'` (reason `Sent, but the device didn't answer`) without retrying, so a link never opens twice and the user can still send it again. A request counts as out once the session's writer takes it from the outbox: one still waiting there when the session ends never goes out and stays queued. Clips, task alerts, and camera requests remain at-least-once.

### Sealed Queue Content (`QueueSeal`)

Clipboard text and images, links and task alerts in `send_queue` are sealed with the platform `KeyProtector` before they reach SQLite: `payload_json` holds `sealed1:` and base64, `payload_blob` holds sealed bytes, and `title` and `detail` hold a plain label, with the real ones worked out when the row is read. Rows from older versions are sealed at startup, followed by `VACUUM`, and `secure_delete` is on. These kinds are deleted when they expire rather than kept as `expired`. Clearing clipboard history removes waiting clips, and clearing everything also removes waiting links and alerts. File items keep their names and paths in the clear, and stay for Retry.

## Encrypted Clipboard History (`clipboard_history/`)

Recent clipboard items are persisted in `<data_dir>/clipboard_history.enc` and `<data_dir>/clipboard_images/<id>.enc`:

- **At-Rest Protection (`KeyProtector`)**: Both the CBOR index (`clipboard_history.enc`, prefixed with 5-byte magic header `NLCB\x01`) and each image file (`clipboard_images/<id>.enc`, prefixed with 5-byte magic header `NLCI\x01`) are sealed directly via `KeyProtector::seal` and `KeyProtector::open` (`DpapiKeyProtector` using Windows DPAPI tied to the user logon credential on Windows, or `KeystoreKeyProtector` using AES-256-GCM inside Android Keystore on Android).
- **Choices kept apart**: Whether the history is on, Incognito and its limits are also in `clipboard_history.choices.json`, with no clips in it. When the index can't be opened and is cleared, the new one takes them from there; if that file isn't there either, the history stays off until it's turned on. So does one that takes the place of an index set aside as `clipboard_history.enc.bad`.
- **Atomic Writes**: Updates write to `.tmp` files (`clipboard_history.enc.tmp` and `<id>.enc.tmp`) and atomically rename them into place.
- **Retention Limits**:
  - Up to `MAX_CLIPBOARD_HISTORY = 50` unpinned entries by default; the PC's settings can change it.
  - Unpinned entries go after 7 days by default (`MAX_CLIPBOARD_AGE_SECS`).
  - Maximum single image size: `MAX_IMAGE_BYTES = 16 MiB`; maximum total image vault size: `MAX_IMAGES_TOTAL = 128 MiB`.
- **Sensitive Content Filtering**: Clips flagged as sensitive (`ClipMeta::is_sensitive`, such as password manager entries with `ClipboardDescription` / `ExcludeClipboardContentFromMonitorProcessing`) or one-time passcodes (OTPs) are excluded from persistent history.
