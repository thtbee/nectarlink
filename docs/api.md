# NectarLink Local Authenticated Automation API (`docs/api.md`)

NectarLink for Windows and Linux includes an opt-in, loopback-only HTTP/JSON API (`127.0.0.1:<port>`, default port `53320`) designed for local desktop automation tools:

- **PowerToys Command Palette / PowerToys Run** (an [example](guide/examples/powertoys/README.md) in Rust)
- **AutoHotkey / Raycast for Windows / Flow Launcher**
- **PowerShell & CLI scripts**
- **Desktop shell panels**, such as the community [NectarLink plugin for Noctalia](https://noctalia.dev/plugins/community/nectarlink) by @vladikchi (see [Niri and Noctalia](guide/niri-and-noctalia.md))

### API level

`GET /v1/devices` says which level of the API this app has in `api`. Routes and fields are only ever added within `/v1`; a tool can check `api` before it uses something newer.

| Level | Since | Added |
| --- | --- | --- |
| 1 | 0.1.0 | Devices, send, clipboard, notify, ring, Play on phone, camera, timeline. Notifications and messages from 0.1.6. |
| 2 | 0.1.7 | A phone's switches and sessions, typing on it, its Messages, Calls, Photos and Apps and this PC's Deck a page at a time, and the actions on them. Stopping a ring. |
| 3 | 0.1.8 | What a desktop widget shows, in one answer that waits for a change, and its buttons. |
| 4 | 0.1.9 | For a desktop widget: whether a phone has notifications to clear (`clearable`), and clearing them; the phones' notifications (`?notifications=1`), dismissing them and opening one to answer it; a device's `kind`. [A program's status in Nectar Island](#post-v1island). What a tool does goes by [the same questions as for AI agents](#questions-and-the-activity-log). |

Level 2 was worked out with @vladikchi for the Noctalia plugin (Discussion #511).

---

## 1. Enabling the API & Discovering the Token

The Local API is **off by default**. Enable it in **Settings → Connection → Local automation API** (or set `"localApiEnabled": true` in `desktop-settings.json` in the data folder: `%LOCALAPPDATA%\Nectarlink` on Windows, `~/.local/share/Nectarlink` on Linux).

When enabled, NectarLink binds strictly to `127.0.0.1:<localApiPort>` (default `53320`) and writes `api-token.json` to the same folder (`%LOCALAPPDATA%\Nectarlink\api-token.json`, `~/.local/share/Nectarlink/api-token.json`), readable only by you:

```json
{
  "port": 53320,
  "token": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
}
```

The token stays the same until you turn the API off, or until something else has its port when NectarLink starts: then `api-token.json` is removed, Settings says so, and the next start makes a new token. So read the file for each run rather than keep a copy.

NectarLink asks you before a tool with the token sends a text, places a call, presses a Deck tile or sends a file from a folder you haven't chosen: see [Questions and the activity log](#questions-and-the-activity-log). For an AI agent, use [agent access](agents/README.md): there each agent has its own permissions.

---

## 2. Security Model

1. **Loopback-only binding**: The server binds to `127.0.0.1` and is never exposed to LAN interfaces.
2. **256-bit Bearer Token**: Every request but [`GET /v1/hello`](#get-v1hello) must include:
   ```http
   Authorization: Bearer <64-hex-char-token>
   ```
   Tokens are compared in constant time. Missing or invalid tokens receive `401 Unauthorized` (`{"ok":false,"error":"unauthorized"}`).
3. **Browser Cross-Origin Protection**: Any HTTP request containing an `Origin` header (automatically attached by web browsers on cross-origin `fetch` / `XMLHttpRequest` calls) is rejected before routing with `403 Forbidden` (`{"ok":false,"error":"forbidden"}`).
4. **Private data has its own switch**: a phone's notifications, conversations, call history and photos answer only while **Notifications and messages** is on (see [Notifications and messages](#notifications-and-messages)). Apps hidden in NectarLink stay out of every answer. The chats of WhatsApp, Signal and other chat apps also need **Notifications** and **Messages** on for that phone in NectarLink, as they do for an AI agent.
5. **A named phone is the only one used**: where a request takes `device`, it is a device's ID (as `GET /v1/devices` writes it), the start of one, its name, or part of its name. Use the ID where you can: a device can change its name. A whole name wins over part of another's only when you gave it on this PC. When that matches no paired device, or more than one, the request does nothing and answers `409` (`no_device`) or `404` (`unknown_device`), never another phone. Without `device`, the first online phone is used, else the first paired one.

### Questions and the activity log

What a tool does passes the same gateway as what an [AI agent](agents/README.md) does. The question comes up in NectarLink's window and names **Local automation API**; a tool can't answer it.

| Asked | What |
| --- | --- |
| Every time | Sending a text, replying in a chat, placing a call. A Deck tile that runs a command, types text or shuts the PC down |
| Until you pick **Always from this folder** | Sending files. The folders are under **Settings › AI agents › Folders agents can send files from**, one list for agents and tools. A file in one goes without a question |
| Until you pick **Always allow for tools** | Opening a link on a device, answering, declining or silencing a call, copying a photo to the PC, opening the phone's screen or an app in a window, changing a phone's switch, typing on the phone. Any other Deck tile, each by itself |
| Once for each program | Showing a status in Nectar Island. Your answer is kept; change it under **Settings › AI agents › Programs in Nectar Island** |
| Never | Everything else: ringing, the clipboard, `notify`, Play on phone, the camera, a widget's buttons, reading |

Files and folders that hold keys or logins are refused, wherever they are. **Settings › AI agents** lists what you always allow, with **Ask again**, and what tools did, under **Activity**. Reading isn't listed, nor is each status in Nectar Island, only the question about it. Agent access can stay off for all of this.

The request waits for your answer, up to 45 seconds for each question (`/v1/send` can have two, for its files and its link), so give it that long. Nothing happens unless the answer is `"ok": true`:

| Answer | Meaning |
| --- | --- |
| `403` `denied_by_user` | You said no. After three in ten minutes, what asks you is paused |
| `403` `paused` | Paused. After three no's that's only what would ask you: what never asks, what you always allow and files from chosen folders go on. **Pause** under **Settings › AI agents** stops everything a tool does, but not reading. **Resume** there ends either |
| `403` `denied` | Not allowed: the device's own permission is off, or the file holds keys or logins |
| `409` `waiting_for_user` | No answer yet. The window stays for two minutes: send the same request again, and it goes once you allow it. What you allowed of it already isn't asked about again |
| `409` `not_answered` | The window closed without an answer |
| `429` `rate_limited` | Too many: 5 texts, replies and calls in a minute and 30 in a day, or three questions waiting already |

These carry a `message` too, in English.

A route that takes longer than 25 seconds, not counting your answers, answers `504` (`{"ok":false,"error":"timeout"}`). An action may still have happened then. Past 64 requests at a time, `503` (`too_many_requests`).

---

## 3. Endpoints

### `GET /v1/hello`

Shows that NectarLink answers on this port, before a tool sends its token. Takes no token (new in 0.1.8). Ask with a new random nonce each time, 32 lowercase hex characters: `?nonce=00112233445566778899aabbccddeeff`.

**Response (`200 OK`)**:
```json
{ "ok": true, "proof": "9474eaae11d2522f2d7e9ee09b6e14d2d7d23ff4d371724dba4daf842e13c417" }
```

`proof` is, in lowercase hex, the HMAC-SHA256 of `nectarlink local api v1|<nonce>|<port>`. The key is the token's SHA-256, as 64 lowercase hex characters (the text, not its bytes). Work it out with the token and the port from `api-token.json`, and go on only when it's the same. The one above is for that nonce, port `53320` and a token of 32 times `ab`. `400` with `invalid_nonce` when the nonce isn't one.

---

### `GET /v1/devices`

Lists paired devices with connection state and battery status.

**Response (`200 OK`)**:
```json
{
  "ok": true,
  "api": 4,
  "devicesReady": true,
  "privateMessages": true,
  "privateReadEpoch": "3",
  "notificationPolicy": {
    "instance": "5f0c...64 hex",
    "revision": "1180591620717411303",
    "hidden": ["9a41...64 hex"]
  },
  "localMessageThreads": true,
  "pageCacheV2": true,
  "devices": [
    {
      "id": "a1b2c3...",
      "name": "Pixel 9 Pro",
      "nickname": "Work phone",
      "platform": "android",
      "online": true,
      "link": "lan",
      "asleep": false,
      "battery": {
        "level": 84,
        "charging": true,
        "fullInMinutes": 35
      },
      "ringing": false,
      "smsAllowed": true,
      "appWindowsAllowed": false,
      "controls": {
        "state": { "dnd": false, "ringer": "ring", "flashlight": false, "volume": 60, "brightness": 40, "wifi": true, "bluetooth": true },
        "allowed": { "dnd": true, "ringer": true, "flashlight": true, "wifi": true, "bluetooth": true, "hotspot": true }
      }
    }
  ]
}
```

- `nickname` is the name the user gave the device on this PC, `null` without one. A `device` in a request can be either name.
- `link` is `lan`, `usb` (the cable, through adb), `usbnet` (the cable, through the phone's USB tethering), `relay`, `bluetooth`, `connecting` or `offline`.
- `asleep` is `true` for an iPhone whose app isn't open: `online` is `false` and `link` is `offline` then, and nothing is wrong. What's sent waits until it's opened. After 12 hours it's `false` again.
- `devicesReady` is `false` until the app has loaded its paired devices, so an empty list then doesn't mean nothing is paired.
- `battery.fullInMinutes` is the phone's estimate while charging, else `null`.
- `smsAllowed` and `appWindowsAllowed` say whether the phone's texts and app windows work from this PC right now; `null` while the phone is offline.
- `controls.state` is the phone's switches as it last reported them (`null` before it has); `controls.allowed` says which [`POST /v1/phone-toggle`](#post-v1phone-toggle) can change now. The hotspot is never reported, only changed.
- `privateMessages` says whether **Notifications and messages** is on. `privateReadEpoch` changes each time it's turned on, so a tool that saw it go from one value to another knows it was off in between and drops what it kept.
- `notificationPolicy` (with `privateMessages` only) lists the apps hidden in NectarLink, without naming them: each app is a 64-character scope that also comes with its notifications and chats (`appScope`). Scopes change when the app restarts (`instance` changes with them); `revision` changes when the hidden apps do.
- `localMessageThreads` and `pageCacheV2` say that [`POST /v1/page`](#post-v1page) takes `local_only`, `thread_index`, `photo_rows_only` and `photo_ids`.

---

### `POST /v1/send`

Sends files, a URL, or text to a paired phone (defaults to the first online or paired phone when `device` is omitted).

**Request Body**:
```json
{
  "device": "Pixel 9 Pro",
  "paths": ["C:\\Users\\Alice\\Pictures\\diagram.png"],
  "url": "https://example.com",
  "text": "Meeting notes"
}
```

**Response (`200 OK`)**:
```json
{ "ok": true }
```

`409` with `no_device` when no phone is paired or `device` names none, and `unavailable` while the app is still starting; nothing is sent then.

Files from a folder you haven't chosen, and a `url`, [ask you first](#questions-and-the-activity-log). When one part isn't allowed, nothing is sent. `400` with `invalid_path` for a path that isn't absolute or is on the network, and `invalid_url` for an address that isn't `http` or `https`.

Folders go with everything in them, but empty folders and symbolic links are left out. `400` with `nothing_to_send` when that leaves no file and there's no `url` or `text` either.

---

### `GET /v1/clipboard`

Returns the current PC clipboard text and up to 20 recent clipboard history entries.

**Response (`200 OK`)**:
```json
{
  "ok": true,
  "text": "Current clipboard text",
  "history": [
    {
      "id": "clip_00000022",
      "kind": "text",
      "preview": "Current clipboard text",
      "deviceName": "Pixel 9 Pro",
      "incoming": true,
      "timestamp": 1730000000,
      "pinned": false
    }
  ]
}
```

`history` holds the 20 most recent items, newest first. `kind` is `text` or
`image` (an image's `preview` is empty), `incoming` says whether it came from
`deviceName` or was sent to it, and `timestamp` is in Unix seconds.

---

### `POST /v1/clipboard`

Copies `text` to the PC clipboard and pushes it to the target phone.

**Request Body**:
```json
{
  "text": "Copied from script",
  "device": "Pixel 9 Pro"
}
```

**Response (`200 OK`)**:
```json
{ "ok": true, "sent": true }
```

`sent` is `false` when only the PC's clipboard has it: no phone is paired, or it couldn't be sent. `409` with `no_device` when `device` names no paired phone; the PC clipboard is left as it was.

---

### `POST /v1/notify`

Sends a task/alert notification to the paired phone.

**Request Body**:
```json
{
  "title": "Build completed",
  "body": "cargo test finished in 14s",
  "device": "Pixel 9 Pro"
}
```

**Response (`200 OK`)**:
```json
{ "ok": true }
```

`409` with `no_device` when no phone is paired or `device` names none, and `unavailable` while the app is still starting. When it can't be sent, the error says why (`offline`, `denied` or `send_failed`).

---

### `POST /v1/ring`

Rings the paired phone ("Find phone"), or with `"on": false` stops it.

**Request Body**:
```json
{
  "device": "Pixel 9 Pro",
  "on": true
}
```

**Response (`200 OK`)**:
```json
{ "ok": true, "on": true }
```

`409` with `no_device` when no phone is paired or `device` names none, `502` with `ring_failed` when the phone couldn't be asked. `ringing` in `GET /v1/devices` says whether it rings.

---

### `POST /v1/play-on-phone`

Play on phone: what one of this PC's players plays moves to the phone,
streamed from the PC, or for protected streaming services, opened in the
service's app while the PC pauses. The phone shows a notification to tap.

**Request Body** (optional):
```json
{
  "player": "Chrome"
}
```

Without `player`, the player that's playing (else the first one).

**Response (`200 OK`)**:
```json
{ "ok": true, "player": "Chrome" }
```

`404` with `"nothing_playing"` when no player is there, `409` with
`"no_phone"` when no phone is online.

---

### `POST /v1/camera`

Triggers Continuity Camera on the paired phone (`"photo"` or `"scan"`).

**Request Body**:
```json
{
  "mode": "scan",
  "device": "Pixel 9 Pro"
}
```

**Response (`200 OK`)**:
```json
{
  "ok": true,
  "mode": "scan"
}
```

It opens on that phone only, waiting for it while it's offline. `409` with `no_device` when no phone is paired or `device` names none, and `camera_unavailable` when the app can't ask it now.

---

### `POST /v1/island`

Shows a program's status in Nectar Island: a name, an icon, a short text, and if you like a value, a time and a few lines for the opened Island (new in 0.1.9, [#1506](https://github.com/offhive/nectarlink/issues/1506)). There are [example scripts](guide/examples/island-status/README.md) for Windows, Linux and macOS.

**Request Body**:
```json
{
  "program": "My quota",
  "icon": "sparkle",
  "text": "62% of the session left",
  "value": 62,
  "resetsAt": 1798812300,
  "lines": [
    { "label": "Session", "value": "62%" },
    { "label": "Week", "value": "80%" }
  ],
  "seconds": 600
}
```

**Response (`200 OK`)**:
```json
{ "ok": true }
```

- `program` (needed) is the name you're asked about, always shown with the status: 2 to 24 characters, without `? ! : ; " < > / \ | @`, hidden characters or NectarLink's own name. Upper and lower case count as the same. All tools share one token, so a program is the name it gives itself: keep to one.
- `text` (needed) is one line of up to 60 characters.
- `icon` is one of `alarm`, `apps` (the default), `battery`, `bolt`, `book`, `check`, `code`, `coffee`, `dashboard`, `desktop`, `download`, `file`, `folder`, `gamepad`, `globe`, `heart`, `history`, `home`, `moon`, `person`, `refresh`, `sparkle`, `star` and `terminal`. Pictures of your own aren't taken.
- `value`, from 0 to 100, is drawn as a ring and a percentage.
- `resetsAt` or `endsAt` (not both), in Unix seconds and at most a year ahead, shows when in the opened Island. Once it has passed, it's left out.
- `lines` holds up to three lines for the opened Island, or two with a time: `label` up to 24 characters, `value` up to 32.
- `seconds`, from 5 to 86400, is how long the status stays without a new one: 600 when left out.

A program has one status. Sending again replaces it and starts its time anew; the same call with `{ "program": "My quota", "remove": true }` takes it away. It's also gone when NectarLink closes, when the API is turned off or **Pause** is used for it, and when you turn the program off.

A longer text is cut, and line breaks, hidden characters and direction marks are left out. Everything is shown as plain text: HTML is shown as it's written, and a link can't be clicked.

Calls, transfers, media and notifications come first, and the status is back after them. With several programs the newest shows, and a button in the opened Island goes to the next. In a Mac's menu bar there's no status, only in the floating pill.

The first status of a program [asks you](#questions-and-the-activity-log), and the request waits for the answer. A no is kept too: the program isn't asked about again until you take it off the list.

| Answer | Meaning |
| --- | --- |
| `400` | `invalid_program`, `invalid_text`, `invalid_icon`, `invalid_value`, `invalid_time`, `invalid_lines`, `invalid_seconds` or `invalid_json`. Nobody is asked |
| `403` `denied_by_user` | You said no just now |
| `403` `denied` | You turned this program off |
| `403` `paused` | As [for the rest of the API](#questions-and-the-activity-log) |
| `409` `island_off` | Nectar Island is off, or in the Mac's menu bar |
| `409` `waiting_for_user` | No answer yet, or another request of this program waits for it. When nobody answers for two minutes, the question goes, and comes back with a request an hour after it was asked |
| `409` `not_answered` | Nobody answered in time |
| `429` `too_often` | Less than a second after its last one |
| `429` `too_many` | Four programs show something already |
| `429` `rate_limited` | Three questions are waiting already, or 30 programs are on the list |

---

### `GET /v1/timeline`

Returns recent cross-device timeline items. Accepts optional query parameters `?limit=20&q=<filter>`.

**Response (`200 OK`)**:
```json
{
  "ok": true,
  "items": [
    {
      "id": 42,
      "kind": "file",
      "direction": "incoming",
      "deviceId": "a1b2c3...",
      "timestamp": 1730000000,
      "title": "notes.txt",
      "detail": "File",
      "target": "C:\\Users\\you\\Downloads\\Nectarlink\\notes.txt",
      "sizeBytes": 5
    }
  ]
}
```

`kind` is one of `file`, `clip`, `link`, `photo`, `recording`, `session` or
`message` (a chat note). `photo` and `message` items are only
there while **Notifications and messages** is on.
`timestamp` is in Unix seconds, and `target` is the saved path (several are
separated by newlines) or the link. For a `message` it's empty, or `waiting` or
`sending` until the other device has the note, or `failed` when it can't be sent.

### Notifications and messages

These are off even when the API is on: the two routes below, and the
Messages, Calls and Photos pages of [`POST /v1/page`](#post-v1page). Turn on
**Notifications and messages** under **Settings → Connection → Local automation API**
(`"localApiPrivate": true` in `desktop-settings.json`). Until then they answer
`403` (`{"ok":false,"error":"not_allowed"}`), and a read that was under way
when it was turned off answers that too. The two routes below take an optional
`?device=` (an ID, the start of one, or a device's name); a device that isn't
paired answers `404` (`unknown_device`).

### `GET /v1/notifications`

The phone notifications shown on this PC, newest first, with ongoing ones
(calls, timers, downloads) first as in the feed. Apps hidden in NectarLink stay
out. Optional `?limit=20` (1 to 100).

**Response (`200 OK`)**:
```json
{
  "ok": true,
  "notifications": [
    {
      "id": "0|com.whatsapp|1|null|10123",
      "deviceId": "a1b2c3...",
      "app": "com.whatsapp",
      "appName": "WhatsApp",
      "title": "Sam",
      "text": "On my way",
      "sub": null,
      "timestamp": 1730000000,
      "silent": false,
      "ongoing": false,
      "key": "0|com.whatsapp|1|null|10123",
      "appScope": "9a41...64 hex",
      "timestampMs": 1730000000123
    }
  ]
}
```

`timestamp` is in Unix seconds and `timestampMs` in milliseconds. `key` is the
same as `id`. `appScope` stands for the app without naming it, as in
`notificationPolicy`.

### `GET /v1/messages`

Conversations, newest first, with unread counts: SMS and MMS from each
connected Android phone (`"kind": "sms"`), and chats from notifications such as
WhatsApp or Signal kept on this PC (`"kind": "chat"`), unless **Show chat apps in
Messages** is off in NectarLink. A phone that doesn't
answer within 5 seconds leaves its SMS out.

The numbers are the ones the app shows. A conversation's `unread` is how many of
its messages are new: they came in and weren't read on this PC, nor seen on a
phone that says so. `unreadTotal` is how many conversations have something new, as
on **Messages** in the sidebar.

**Response (`200 OK`)**:
```json
{
  "ok": true,
  "unreadTotal": 3,
  "threads": [
    {
      "id": "42",
      "deviceId": "a1b2c3...",
      "kind": "sms",
      "app": "",
      "appName": "SMS",
      "title": "Sam",
      "group": false,
      "lastMessage": "See you at 6",
      "unread": 2,
      "timestamp": 1730000000
    }
  ]
}
```

---

### Sessions, switches and typing (level 2)

These take `device` as a device's full ID, as `GET /v1/devices` writes it.

### `GET /v1/sessions`

Each paired phone's sessions, and which it can start now.

**Response (`200 OK`)**:
```json
{
  "ok": true,
  "devices": [
    {
      "id": "a1b2c3...",
      "allowed": { "pc_audio": true, "watch": false, "phone_audio": true, "screen": true, "webcam": true, "keyboard": true },
      "pc_audio": "off",
      "watch": "off",
      "phone_audio": "playing",
      "screen": "off",
      "webcam": "off",
      "keyboard": "enabled"
    }
  ]
}
```

| Kind | What it is | States |
| --- | --- | --- |
| `pc_audio` | This PC's sound playing on the phone | `off`, `enabled` |
| `watch` | Play on phone: the video playing on this PC, on the phone | `off`, `asking`, `watching` |
| `phone_audio` | The phone's sound playing on this PC | `off`, `asking`, `playing` |
| `screen` | The phone's screen in a window on this PC | `off`, `asking`, `showing`, `ended` |
| `webcam` | The phone as this PC's webcam | `off`, `asking`, `streaming` |
| `keyboard` | Typing on the phone from this PC, without mirroring | `off`, `enabled` |

`watch` is allowed only while a video plays on this PC, and only for the phone Play on phone picks (the first online phone that can watch).

### `POST /v1/session`

Starts or stops a session, as the app's own buttons do. Opening `screen` [asks you first](#questions-and-the-activity-log). The phone may still ask its user (to share its screen, say), and the first time this PC's sound goes to a phone, the PC asks.

**Request Body**:
```json
{ "device": "a1b2c3...", "kind": "screen", "on": true }
```

**Response (`200 OK`)**:
```json
{ "ok": true, "accepted": true }
```

`accepted` means it was asked for, not that it runs yet: read `GET /v1/sessions` to see. Errors: `400` with `invalid_json` or `invalid_session`; `409` with `no_device` (not paired), `unavailable` (the phone is offline or can't do it now), `another_device` (another phone has that session; it's never moved over) or `nothing_playing`; `502` with `session_failed`. Stopping works while the phone is offline.

### `POST /v1/type`

Types text on a phone whose `keyboard` session is on: up to 16 KiB, in order with anything else typed. It [asks you first](#questions-and-the-activity-log).

**Request Body**:
```json
{ "device": "a1b2c3...", "text": "On my way" }
```

**Response (`200 OK`)**:
```json
{ "ok": true, "sent": true, "confirmation": "transport_only" }
```

The phone doesn't confirm typing, so `sent` means it went to the phone. Errors: `400` with `invalid_text`; `409` with `keyboard_off` or `unavailable`.

### `POST /v1/phone-toggle`

Changes one of a phone's switches: `dnd`, `ringer`, `flashlight`, `wifi`, `bluetooth` or `hotspot`. The ringer takes `mode` (`ring`, `vibrate` or `silent`), the others `on`. Turning Wi-Fi off can cut the phone off from the PC, so it also needs `"confirm_disconnect": true`. It [asks you first](#questions-and-the-activity-log).

**Request Body**:
```json
{ "device": "a1b2c3...", "id": "ringer", "mode": "vibrate" }
```

**Response (`200 OK`)**:
```json
{ "ok": true }
```

The phone reports its new state in `controls.state` of `GET /v1/devices`. Errors: `400` with `invalid_toggle` or `invalid_toggle_value`; `409` with `confirmation_required` or `unavailable` (see `controls.allowed`); `502` with `toggle_failed`.

---

### Widgets (level 3)

For a widget on the desktop or in a panel: each device's battery and connection, and what's playing. It has no messages, calls or photos, and players of apps hidden in NectarLink stay out. Of notifications it says only whether there are any to clear, unless you [ask for them](#notifications-for-a-widget).

### `GET /v1/widget`

**Response (`200 OK`)**:
```json
{
  "ok": true,
  "api": 4,
  "revision": "5f0c2b9e4d7a40c1",
  "devicesReady": true,
  "devices": [
    {
      "id": "a1b2c3...",
      "name": "Work phone",
      "platform": "android",
      "kind": "phone",
      "online": true,
      "link": "lan",
      "lastSeen": null,
      "battery": { "level": 84, "charging": true, "fullInMinutes": 35 },
      "ringing": false,
      "clearable": true
    }
  ],
  "media": {
    "device": "a1b2c3...",
    "player": "org.example.music",
    "app": "Music",
    "title": "A song",
    "artist": "A band",
    "playing": true,
    "durationMs": 180000,
    "positionMs": 42000,
    "positionAt": 1730000000123,
    "actions": ["pause", "next", "previous"],
    "artPath": "/home/you/.local/share/Nectarlink/cache/art/a1b2c3-0123456789abcdef.jpg"
  }
}
```

- `name` is the name the user gave the device, else its own. `kind` (level 4) is `phone`, `tablet`, `desktop`, `laptop`, `server` or `unknown`. `link` and `battery` are as in `GET /v1/devices`. `lastSeen` is in Unix seconds, only while the device is offline (`null` if it never connected). `clearable` (level 4) says whether the device is connected and has notifications that **Clear all** in NectarLink would clear.
- `media` is the player NectarLink's tray icon acts on, on a phone or this PC (`"device": null`), or `null` when there's none. `title`, `artist`, `durationMs`, `positionMs` and `artPath` can be `null`.
- `positionMs` was right at `positionAt` (Unix milliseconds) and moves on by itself while `playing`.
- `revision` changes when anything here does. The position moving on is no change, but a jump to another one is.

**Don't ask on a timer.** Pass the last `revision` as `?since=5f0c2b9e4d7a40c1`: the answer comes when something is different, or after 20 seconds as it is then. Ask again with the `revision` it has. Up to 16 requests can wait at a time; more get `503` (`too_many_requests`). When the API is turned off meanwhile, the answer is `409` (`unavailable`) or the connection closes. After an error, wait a few seconds before you ask again.

Names and titles were written by other people and apps: show them as plain text, and never put them in a command.

#### Notifications for a widget

With `?notifications=1` (level 4) the answer also has `notifications`: a list, or `null` while [Notifications and messages](#notifications-and-messages) is off. A new one, or one that goes, changes the `revision`; use the same query each time, because the `revision` depends on it.

```json
"notifications": [
  {
    "deviceId": "a1b2c3...",
    "key": "0|com.whatsapp|1|null|10123",
    "app": "com.whatsapp",
    "appScope": "9a41...64 hex",
    "appName": "WhatsApp",
    "iconPath": "/home/you/.local/share/Nectarlink/cache/icons/com.whatsapp.png",
    "contentHidden": false,
    "title": "Sam",
    "text": "On my way",
    "timestampMs": 1730000000123,
    "dismissible": true,
    "replies": true
  }
]
```

- They are the ones that made a sound or popped up on a connected phone, newest first, up to 20 for each phone with **Notifications** on in NectarLink. Apps hidden in NectarLink stay out. A text is cut after 500 characters.
- A widget is always in sight, so this has what the phone's own lock screen shows: what that leaves out isn't here, and where it hides the content, `contentHidden` is `true` and `title` and `text` are `null`. A phone with NectarLink before 0.1.9 doesn't say, and its notifications come whole.
- `replies` says that it can be answered: `reply` opens it in NectarLink. `iconPath`, `title` and `text` can be `null`.

### `POST /v1/widget`

**Request Body**:
```json
{ "action": "pause", "device": "a1b2c3...", "player": "org.example.music" }
```

| `action` | What it does | Takes |
| --- | --- | --- |
| `ring`, `stop_ring` | Rings the device, or stops it | `device` |
| `send_clipboard` | Sends what's copied on this PC, like **Send clipboard** in the app: NectarLink says how it went, and what's marked private or comes from an excluded app stays on the PC | `device` |
| `clear_notifications` (level 4) | Clears all of the phone's notifications, here and on the phone, like **Clear all** in the app but without a question: ask before you send it | `device`, always |
| `dismiss` (level 4) | Dismisses one notification, here and on the phone | `device` and `key` |
| `reply` (level 4) | Opens a notification in NectarLink with its reply field ready. The user writes and sends it there | `device` and `key` |
| `play`, `pause`, `next`, `previous` | For the player it names, never another one | `player` and `device` from `media` (no `device` for this PC's) |
| `open` | Shows NectarLink's window | |

Without `device`, `ring`, `stop_ring` and `send_clipboard` go to the first online device, else the first paired one.

**Response (`200 OK`)**:
```json
{ "ok": true, "accepted": true }
```

`accepted` means it was asked for; the next `GET /v1/widget` shows what came of it. Errors: `400` with `invalid_json` or `invalid_action`; `404` with `no_player` (it's gone); `409` with `no_device` or `unavailable` (NectarLink is starting, the player can't do that now, or the phone to clear isn't connected); `502` with `ring_failed`.

`dismiss` and `reply` answer `403` (`not_allowed`) while Notifications and messages is off, and `404` (`no_notification`) when the notification isn't one the widget would show. `unavailable`: the phone won't dismiss it, or its app takes no reply.

### As a command

A widget that can run a command but not read files, such as [ours for KDE Plasma](../desktop/plasma/README.md), uses `nectarlink-agent`, which is installed next to the app. It finds the port and the token itself, makes sure NectarLink answers there ([`GET /v1/hello`](#get-v1hello)), and prints the same JSON on one line:

```sh
nectarlink-agent widget                            # now
nectarlink-agent widget --since 5f0c2b9e4d7a40c1   # when something is different (up to 20 seconds)
nectarlink-agent widget --follow                   # a line now and one for each change
nectarlink-agent widget ring --device a1b2c3...
nectarlink-agent widget pause --player org.example.music --device a1b2c3...
nectarlink-agent widget send --device a1b2c3... -- photo.jpg notes.pdf
nectarlink-agent widget --notifications            # with the phones' notifications; also with --since and --follow
nectarlink-agent widget dismiss --device a1b2c3... --key '0|com.whatsapp|1|null|10123'
nectarlink-agent widget reply --device a1b2c3... --key '0|com.whatsapp|1|null|10123'
```

`send` is [`POST /v1/send`](#post-v1send) for files and folders, with that answer and its errors; one more, `invalid_path`, is for a name that isn't UTF-8. Put `--` before the files, so a name that starts with `-` stays a name. It waits up to 48 seconds, so for your answer too.

It also answers `{"ok":false,"error":"api_off"}` while the API is off, and `app_closed` while NectarLink isn't running or something else answers on its port, both with exit code 3. With `--since` it takes 5 seconds over an error, so a widget can run it again each time it ends. `--follow` says an error once and goes on when NectarLink is back.

---

### Pages (level 2)

A phone's Messages, Calls, Photos and Apps, and this PC's Deck, a page at a time. Reading a page never acts.

### `POST /v1/page`

**Request Body**:
```json
{ "device": "a1b2c3...", "page": "messages", "offset": 0, "limit": 20 }
```

`device` is a device's full ID. `page` is `messages`, `calls`, `photos`, `apps` or `deck`; Messages, Calls and Photos need [Notifications and messages](#notifications-and-messages). Every page takes `limit` (1 to 96) and `force` (ask the phone again rather than reuse a list it sent moments ago); `offset` (up to 5000) where noted.

**Response (`200 OK`)**:
```json
{ "ok": true, "items": [ ... ], "more": true }
```

`more` says whether another page follows.

| Page | Asks with | Rows | Also |
| --- | --- | --- | --- |
| `messages` | `offset`, `limit` (20) | Conversations, newest first. Texts: `id`, `kind: "sms"`, `title`, `subtitle` (the last message), `date` (Unix ms), `unread` (how many are new, as `GET /v1/messages` counts them), `reply`, `addresses`. Chats from notifications: the same with `kind: "chat"`, `appName` and `appScope` instead of `addresses`. | `smsIncomplete: true` when the phone's texts couldn't be read (chats still come). `local_only: true` leaves the phone's texts out, `thread_index: true` returns every conversation at once. |
| `messages` with `thread` | `before` (Unix ms), `limit` | A text conversation's messages, newest first: `id`, `title` (the number), `subtitle` (the text), `date`, `outgoing`, `status`. | `reply`. |
| `messages` with `thread: "chat:..."` | `offset`, `limit` | The chat's last messages as notifications brought them (up to 100, not the app's whole history): `id`, `title` (who sent it), `subtitle`, `date`, `outgoing`. | `reply`, `appScope`. |
| `calls` | `before`, `limit` (20) | Recent calls: `id`, `title`, `number`, `direction`, `date`, `duration` (seconds). | `active` (the call ringing or going on: `id`, `state`, `ringing`, `incoming`, `name`, `number`, or `null`), `log` (call history allowed), `dial`, `control` (can answer). |
| `photos` | `album`, `before` and `before_id` (the last row's `date` and `id`), `limit` (8, at most 24) | Photos and videos, newest first: `id`, `title`, `date`, `size`, `width`, `height`, `duration`, `thumbnailPath` (a JPEG on this PC, or `null`). | `albums` (`id`, `name`, `count`, `cover`). `photo_rows_only: true` returns only thumbnails already on this PC; `photo_ids` (up to 24) returns `{ "id", "thumbnailPath" }` for those rows, the albums and `photoDetailsIncomplete`. |
| `apps` | `search`, `offset`, `limit` (12) | Apps that open in a window: `id`, `title`, `subtitle` (the package), `profile` (`work`, `clone` or `null`), `iconPath` (a PNG on this PC, or `null`). | |
| `deck` | | The Deck's tiles that run on this PC (not **Touchpad**, which opens on the phone): `id`, `title`, `subtitle` (the Deck page), `kind`. What a tile runs or types is never included. | `complete: true`; no phone needed. |

Errors: `400` with `invalid_json` or `invalid_page`; `403` with `not_allowed`, `sms_denied` (texts aren't allowed for this PC) or `feature_denied` (with `feature`, and `upgrade: { "action", "target" }` saying what would unlock it, or `unsupported: true`); `404` with `chat_unavailable` (the chat is gone, or its app is hidden); `409` with `unavailable` (the phone is offline, or didn't answer) or `timeout` (20 seconds).

### `POST /v1/page-action`

Does something on a page: sends a text or reply, dials, fetches a photo, opens an app, runs a Deck tile, or answers, declines or silences a call.

**Request Body**:
```json
{
  "device": "a1b2c3...",
  "action": "reply",
  "request_id": "6f1c2b9e4d7a40c1",
  "confirm": true,
  "id": "chat:com.whatsapp:Sam",
  "text": "On my way"
}
```

| `action` | Takes |
| --- | --- |
| `sms` | `text` (up to 1600 characters) and `recipients` (up to 10 numbers) |
| `reply` | `id` (a `chat:...` conversation that can be replied to) and `text` |
| `dial` | `text`: the number (digits, spaces and `+ * # ( ) -`) |
| `photo` | `id` of a photo: its original comes to this PC like any received file |
| `app` | `id` from the Apps page: opens in a window |
| `deck` | `id` of a tile: runs as a press on the phone would. A tile that restarts the PC doesn't (`restart_not_allowed`) |
| `answer`, `decline`, `silence` | `id` of the call in `active` on the Calls page: only that call, never the next one |

**Response (`200 OK`)**:
```json
{ "ok": true, "accepted": true, "confirmation": "request_only" }
```

`request_only` means it was asked for; the phone doesn't confirm. `photo` answers with `transfer`, the ID of the transfer that brings it.

An action needs `"confirm": true` and a `request_id` (16 to 128 letters, digits and `-`) it hasn't seen, and runs once: a `request_id` is used up even when the action fails, so a tool never sends the same action twice by mistake. One action runs at a time, and one that waits for [your answer](#questions-and-the-activity-log) is running. To send an action again after `waiting_for_user`, use a new `request_id`. Errors: `400` with `invalid_json` or `invalid_action`; `403` with `feature_denied` or `restart_not_allowed`; `404` with `chat_unavailable`; `409` with `busy` (another action is running; the `request_id` isn't used up), `duplicate_request`, `no_call`, `no_app`, `no_tile`, `unavailable`, `action_failed_check_phone` (the phone said no or couldn't be reached), `uncertain_check_phone` (no answer in 20 seconds: it may have happened, so check before trying again) or `request_limit_restart_required` (10,000 actions in a day; a `request_id` is forgotten after 24 hours).

---

## 4. Examples

### PowerShell

```powershell
$cfg = Get-Content "$env:LOCALAPPDATA\Nectarlink\api-token.json" | ConvertFrom-Json
$headers = @{ Authorization = "Bearer $($cfg.token)" }

# List paired devices
Invoke-RestMethod -Uri "http://127.0.0.1:$($cfg.port)/v1/devices" -Headers $headers

# Ring your phone
Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:$($cfg.port)/v1/ring" `
  -Headers $headers -ContentType "application/json" -Body '{}'
```

### curl

```bash
TOKEN=$(jq -r .token "$LOCALAPPDATA/Nectarlink/api-token.json")
PORT=$(jq -r .port "$LOCALAPPDATA/Nectarlink/api-token.json")

curl -s -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:$PORT/v1/devices"
curl -s -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"mode":"photo"}' "http://127.0.0.1:$PORT/v1/camera"
```
