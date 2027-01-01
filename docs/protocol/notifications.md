# Notifications service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A phone mirrors its notifications to paired PCs, which show them (as toasts
and in a feed) and can dismiss them, reply to them and run their actions,
and to paired phones and tablets that offer `notify.show`, which show them
in their own notification shade and dismiss them there.

A server without a screen (device kind `server`) is never sent them. A
server drops `notify.snapshot`, `notify.posted` and `notify.removed` from a
phone too old to know that kind, and keeps nothing of them.

All messages travel on the **control stream** (v0 §4). Notifications are
small, latency matters more than throughput, and their order must be kept:
a `notify.removed` must never overtake the `notify.posted` it removes.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `notify.mirror` | phone | Sends `notify.*` events. Offered once the user granted notification access |
| `notify.live` | phone | Includes `live` metadata on ongoing progress, timer, and Android 16 Live Update notifications |
| `notify.reply` | phone | Handles `notify.dismiss` and `notify.action` |
| `notify.sensitive` | phone | Includes notifications Android hides from apps as sensitive (one-time codes) |
| `notify.show` | phone, tablet | Shows a paired phone's or tablet's notifications; a phone sends them to it as to a PC (PCs needn't offer it) |
| `notify.hide` | any device of this version | Takes `notify.hide` and keeps the notifications of the apps a PC hides |
| `notify.posted.same_pictures` | any device of this version | Takes `notify.posted.same_pictures` (§3): keeps a notification's picture and avatars across its updates |

A PC that doesn't offer anything still receives these events; a peer that
doesn't know them ignores them (v0 §3.1).

## 2. The notification

```
Notification = {
  key:      text,        // The phone's ID for it (Android: StatusBarNotification key), 1 to 256 bytes
  app:      text,        // Package name, e.g. "com.whatsapp"
  app_name: text,        // User-visible app name, e.g. "WhatsApp"
  title:    text?,       // e.g. the sender
  text:     text?,       // The body, expanded if the app provides more
  sub:      text?,       // Secondary line, e.g. a conversation or account name
  when:     int,         // When it happened, Unix milliseconds: the app's own time unless that's in the future, else when it was posted (a timer's start or end as is)
  actions:  [Action],    // In display order, at most 5
  silent:   bool,        // Arrived without sound or pop-up on the phone; don't alert either
  sounded:  bool,        // The sender detected sound for this post; absent means false
  ongoing:  bool,        // The phone won't dismiss it (ongoing or no-clear); absent means false
  lock_screen: text?,    // What the phone's lock screen shows of it: "private" without title and text, "secret" nothing; absent means all of it
  icon:     bytes?,      // The app's icon, PNG, at most 64 KiB (see §2.1)
  image:        bytes?,          // The picture it shows (a photo in a message, a big picture), JPEG, at most 160 KiB
  live:         Live?,           // Ongoing progress, timer, or Android 16 Live Update metadata (see §2.2)
  conversation: Conversation?,   // Notification.MessagingStyle conversation metadata (see §2.3)
}

Action = {
  id:    text,           // Opaque to the PC, 1 to 64 bytes
  title: text,           // Button label, e.g. "Mark as read"
  reply: bool,           // Takes text (an inline reply field)
}
```

Text fields are plain text. Senders **MUST** truncate `title` and `sub` to 256
characters, `text` to 4,096 and action titles to 64; receivers **MUST**
enforce the same limits. A notification with neither `title` nor `text` is
not sent.

`lock_screen` is for places that anyone passing the PC can see, such as a
desktop widget: they leave out what the phone's lock screen would. The feed
and pop-ups don't use it. A receiver reads a value it doesn't know as
`"secret"`. It's what counted when the notification was sent: a change of the
phone's settings shows with its next post or snapshot.

`image` is sent with every post of a notification that shows a picture,
scaled so its longest side is at most 512 pixels, except in a
`notify.posted.same_pictures` (§3) to a receiver that keeps it. Receivers
drop an image over the limit. A snapshot carries pictures only while they
fit its size budget; the rest arrive without one.

### 2.1 App icons

The icon of an app is sent with the **first** notification of that app in a
session (in `notify.posted` or `notify.snapshot`) and omitted afterwards.
Receivers keep the icons they got for the session's lifetime and may cache
them longer, keyed by package name.

### 2.2 Live Updates (`live`)

Ongoing progress bars, timers, and Android 16 Live Updates (rides, deliveries,
navigation, active builds) carry an optional `live` map:

```
Live = {
  v:             uint,         // Schema version (currently 1)
  progress:      uint?,        // Current progress, 0..=max
  max:           uint?,        // Maximum progress (> 0 when determinate)
  indeterminate: bool?,        // True when progress is indeterminate
  chip:          text?,        // Short status pill text (Notification.getShortCriticalText), at most 32 chars
  segments:      [Segment]?,   // Android 16 ProgressStyle segments, at most 16
  points:        [Point]?,     // Android 16 ProgressStyle milestone points, at most 16
  chronometer:   bool?,        // Live elapsed or countdown timer relative to Notification.when
  countdown:     bool?,        // True when the chronometer counts down toward Notification.when
}

Segment = {
  length: uint,                // Relative segment length (> 0)
  color:  uint?,               // Optional 24-bit RGB / 32-bit ARGB color
}

Point = {
  position: uint,              // Position along 0..=max
  color:    uint?,             // Optional 24-bit RGB / 32-bit ARGB color
}
```

Senders coalesce rapid `notify.posted` updates for the same `key` to at most
one update per second while always delivering the final update (`progress >= max`
or `notify.removed`). Silent updates to other notifications are coalesced
the same way to at most one every 2 seconds, always delivering the latest;
an update that alerts goes at once. Receivers pin live notifications above regular
notifications in the feed and update both the feed card and the native toast in
place without re-alerting.

### 2.3 Conversation notifications (`conversation`)

Chat notifications built with `Notification.MessagingStyle` (RCS, WhatsApp,
Telegram, Signal, and other messaging apps) carry an optional `conversation`
map so the PC can present them in a unified Messages inbox alongside SMS:

```
Conversation = {
  v:        uint,            // Schema version (currently 1)
  id:       text?,           // The phone's lasting ID for the chat, at most 256 bytes (notify.chat_id)
  unnamed:  bool?,           // A group without a name: title is only its latest sender (notify.chat_id)
  title:    text,            // Group title or 1:1 contact name, at most 256 chars
  group:    bool?,           // True when MessagingStyle.isGroupConversation is true
  avatar:   bytes?,          // Conversation or contact avatar (JPEG/PNG), at most 16 KiB
  messages: [ChatMessage],   // Chronological (oldest first), at most 25
}

ChatMessage = {
  sender:    text?,          // Display name (omitted when self_sent is true), at most 128 chars
  text:      text,           // Message body, at most 4,096 chars
  time:      int,            // Unix milliseconds
  self_sent: bool?,          // True when sent by the phone's user
  avatar:    bytes?,         // Optional sender avatar (JPEG/PNG), at most 16 KiB
}
```

Two chats of one app can have the same `title`: two contacts, a contact and a
group, or the app under two Android users. A receiver **MUST NOT** treat a title
as the chat's identity. A phone sends `id` and `unnamed` to a peer offering
`notify.chat_id`; the same `id` is the same chat, whatever its title. On Android
it's the notification's user and its conversation shortcut. Without an `id`, a
receiver goes by the notification's `key`: a new key with a known title is another
chat while the known one's notification is still showing. A group is never joined
with a private chat. A `key` can move from one chat to another (an app with a
single notification for its latest message); the chat it left can't be replied to
through it any more.

To avoid duplicating SMS threads that the SMS provider already supplies, a
phone with `sms.read` omits `conversation` when a notification from the default
SMS app matches a message already present in the system SMS/MMS provider.
Replies from the unified inbox use `notify.action` (§4) with the notification's
`reply: true` action (`RemoteInput`).

## 3. Events (phone → PC)

```
t = "notify.snapshot"   b = { items: [Notification] }
t = "notify.posted"     b = Notification
t = "notify.posted.same_pictures"   b = Notification
t = "notify.removed"    b = { key: text }
```

- **`notify.snapshot`** replaces everything the PC holds for this phone. The
  phone sends it right after a session is established, when the user turns
  notifications for that PC on or off (an empty list when off), and when its
  notification listener (re)connects. Items are newest first, at most 100.
  The PC **MUST NOT** alert for snapshot items.
- **`notify.posted`** adds a notification, or replaces the one with the same
  `key` (an update, such as a new message in the same conversation). The PC
  alerts unless `silent` is set or the conversation's last message is
  `self_sent`: that's the user's own, added by the messaging app. A phone sets
  `silent` for those too.
- **`notify.posted.same_pictures`** is a `notify.posted` whose `image`,
  conversation `avatar` and message `avatar`s are left out because they're
  the same, message for message, as in the last `notify.posted` or
  `notify.snapshot` item with this `key` on this session. The receiver puts
  back the ones it kept for the key (each message's avatar at its place) and
  handles it as a `notify.posted`; with none kept, it shows the notification
  without. A phone sends it only to a peer offering
  `notify.posted.same_pictures`: one from before (0.1.6 and earlier) gets
  every post in full.
- **`notify.removed`** removes it: the user or the app dismissed it on the
  phone. The PC removes its toast too.

Apps post a download again with each step, also just after it was dismissed. A
PC **SHOULD** keep a notification dismissed there away while its posts still
have a plain progress bar (`indeterminate` or a `max`, without `segments` or
`points`), and show the first one without. A phone sends no such steps of one
the user swiped away on it, until the first post without a bar.

## 4. Requests (PC → phone)

```
t = "notify.sync"                                    // one-way
t = "notify.hold"      b = { held: bool }            // one-way
t = "notify.hide"      b = { apps: [text] }          // one-way
t = "notify.dismiss"   id = n   b = { key: text }
t = "notify.action"    id = n   b = { key: text, action: text, reply: text?,
                                      chat: { id: text?, title: text, group: bool? }?, label: text? }
t = "ok"               re = n
```

- **`notify.sync`** asks for a fresh `notify.snapshot`, for example after the
  user turned notifications from this phone back on. A phone that doesn't
  mirror notifications ignores it.
- **`notify.hold`** with `held: true` asks the phone to send this PC no
  `notify.posted`, `notify.removed` or `notify.snapshot` until `held: false` or
  the session ends. A PC sends it when it's locked and the user chose that, again
  on reconnecting, and follows `held: false` with `notify.sync`. A phone from
  before this message answers `unsupported`, so a holding PC also drops what
  still arrives.
- **`notify.hide`** lists the apps (package names, at most 1,024, each as a
  notification's `app`) the user hid on this PC. The phone then sends this PC
  nothing from them: no `notify.posted` or `notify.removed` (a key names its
  app), and `notify.snapshot` leaves them out.
  It keeps the list with the pairing, so it already applies when the PC
  reconnects. The whole list comes each time; an empty one hides nothing. A PC
  sends it to phones that offer `notify.hide`, when a session starts and when
  the list changes. A changed list makes the phone send a fresh
  `notify.snapshot`, so a hidden app's notifications leave the PC and a shown
  one's come back.
- **`notify.dismiss`** dismisses the notification on the phone. Dismissing
  one that's already gone succeeds. A PC **SHOULD NOT** send it for an `ongoing`
  notification, nor remove one from its list on a "clear all": Android
  doesn't let the phone dismiss those, so they'd stay on the phone and only
  come back to the PC when the app next updated them. A device runs only a
  few dozen requests like this at once for each peer and answers the rest
  `BUSY`, so a sender clearing many **SHOULD** keep at most 8 in flight to
  one device and send the next as each is answered.
- **`notify.action`** runs an action. For a reply action, `reply` holds the
  text (at most 4,096 characters). The phone answers `ok` once the action ran,
  without waiting for its effect (the message being delivered, for example).
  `chat` is the conversation the PC showed for this `key`, and `label` the title of
  the button (not sent with a reply). A PC sends them to a phone that offers
  `notify.chat_id`, which answers `NOT_FOUND` and does nothing when the
  notification shows another chat by then (another `id`, or without one another
  title or kind), or has another button in that place.

Errors: `DENIED` when the user turned notifications off for this PC,
`NOT_FOUND` when the notification or action no longer exists, `UNSUPPORTED`
when the phone doesn't offer `notify.reply` (for `notify.action`) or can't
dismiss. `notify.dismiss` needs no capability: a PC that forwards its own
notifications to a phone takes it too, so one cleared on the phone leaves the PC's list.

## 5. Privacy

- Notifications are sent only to PCs the user allows (the `notifications`
  device toggle on the phone) and shown only from phones the user allows (the
  same toggle on the PC).
- A notification marked local-only (Android `FLAG_LOCAL_ONLY`) is sent like
  any other. Android means it as "don't bridge this to a watch", not as
  private, and some chat apps (WeChat) mark every message with it. Hiding the
  app on the PC keeps its notifications on the phone.
- An app the user hides on a PC stays on the phone: its notifications aren't
  sent to that PC at all (`notify.hide`).
- Implementations **MUST NOT** log notification content (v0 §11).
