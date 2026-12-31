# Notifications

NectarLink mirrors your phone's notifications to your PC in real time. You can read alerts, reply inline to messages, trigger notification action buttons, track live delivery or timer progress, copy one-time verification codes with one click, and dismiss notifications on both devices at once.

<p align="center">
  <img src="images/notifications-grouped.png" alt="Phone notifications grouped by app on the PC Home screen" width="760">
</p>

## What You Need

| Requirement | Details |
| :--- | :--- |
| **Android Permission** | **Notification access** (`Settings › Notifications › Show notifications on your PC`). On Android 13+, if the switch is grayed out, open **App info › Allow restricted settings** first. |
| **Android Power Level** | `Standard` for all regular notifications, inline replies, actions, and Live Updates. `Elevated` is required on Android 15 and newer if you want to receive notifications that Android's Enhanced Confirmation Mode marks as sensitive (such as SMS one-time verification codes). |
| **Per-Device Toggle** | **Notifications** (enabled by default in **Settings › Notifications** on the PC). |
| **Network** | Local network, USB cable, or **Connect over mobile data**. |

## Step-by-Step Use

### Reading, Grouping, and Dismissing Notifications

1. Open **Notifications** in the left navigation rail (right after **Home**), or click **See all** on the **Notifications** card on **Home**. Active notifications from your paired phones appear newest first, displaying each app's icon, title, body text, timestamp, and any attached photo or big picture. The rail icon shows a badge with the number of notifications that came since you last looked: opening **Notifications**, or opening a notification here or from its pop-up, counts as looking, and it stays that way after a restart. To count everything still on the phone instead, set **Badge counts** to **Everything on the phone** in **Settings › Notifications**.
2. When you have more than one phone paired, each item shows its phone's name, and filter chips at the top let you view all phones together or pick one phone. Use the search box (`Ctrl+F`) to filter by app, title, text, or phone name.
3. When an app posts multiple notifications, NectarLink groups them under a collapsible app header showing the count. Click **+N more** or **Show less** to expand or collapse that app's alerts, or click **Clear N** to dismiss all notifications from that app at once.
4. Click the `x` button on any notification (or focus it with Tab or the Up and Down arrow keys and press `Delete`) to clear it. Click the copy icon to copy a notification's text, or click **Clear all** at the top of the page to clear every notification (or every notification from the phone you filtered to). It asks first, and it stays hidden while you search. **Clear phone notifications…** in the tray icon's menu (on a Mac, the menu bar icon's) opens this page with that question, about every phone. Dismissals synchronize both ways: clearing a notification on your PC removes it from your phone's notification shade, and swiping it away on your phone removes it from your PC. After you dismiss a notification, group, or feed on the PC, a brief **Undo** bar lets you restore it locally if you clicked by mistake. A download you dismiss while it runs stays away until it ends, instead of coming back with each step of its progress; when it's done or fails, that shows once.
5. Click a notification card on your PC while `Elevated` is active (on Android 11+) to open that phone app directly on your PC in its own `app window`. On Android 12 or newer, the window opens on the notification's own conversation or screen, as tapping it on the phone would, and a notification that a tap would clear is cleared from the phone. If that app's window is already open, the notification opens in it and the window comes to the front. When the app can't open it in the window (the notification is gone from the phone, or Android doesn't allow it), the window shows the app's start screen.

### Badge on the App Icon

The count of texts you haven't read here and missed calls you haven't looked at, for every paired phone together, shows on NectarLink's icons so you can tell something's waiting without opening it:

- **macOS:** a number on the Dock icon and beside the menu bar icon. While something is live in the menu bar (a call, a transfer), that shows instead.
- **Windows:** a red dot on the taskbar button and on the tray icon.
- **Linux:** a red dot on the tray icon, and a number on the launcher entry in docks that show Unity launcher badges (GNOME's Dash to Dock, KDE Plasma's task manager). Stock GNOME has neither, and shows nothing there.

It counts the same texts and calls as the rail's badges, and clears as you read them. Turn it off with **Badge on the app icon** in **Settings › Notifications**. It's on by default.

### Replying Inline and Running Notification Actions

1. When a notification supports direct reply (such as a chat message or email), click **Reply** on the notification card in the app or type directly into the Windows notification popup.
2. Type your response and press **Enter** or click **Send**. Your phone sends the reply through the original app's `RemoteInput` handler immediately. If it doesn't reach the phone, a notification on the PC says so, with your text and **Copy text**, and it stays under the phone's notification as **Not sent** while that's there.
3. Action buttons attached to the notification on your phone (such as **Mark as read**, **Archive**, **Remind me**, or **Snooze**) appear as buttons on both the Windows popup and the card in NectarLink. Click any action button to run it on the phone.

### Live Updates, Progress Bars, and Timers

Notifications that report ongoing progress or live time stay pinned at the top of your notification feed and update cleanly in place without re-popping or playing repeated alert sounds:

- **Android 16 Live Updates (`ProgressStyle`)**: Ride-share, food delivery, navigation, and flight tracker notifications display their multi-segment progress bar, current milestone point, and tracker icon live on your PC.
- **Ongoing Progress Bars**: Downloads, uploads, and system tasks update their percentage bar in place.
- **Chronometers and Countdowns**: Active kitchen timers, stopwatches, and ongoing workout timers tick every second in the feed (and in `Nectar Island` when enabled).

### Pop-ups That Stay

For the apps you pick, NectarLink shows a pop-up of its own instead of the system's, and it stays for as long as you choose. It's off until you pick an app; every other app keeps the system's pop-ups.

1. Open **Settings › Notifications › Pop-ups that stay**, click **Choose apps** and turn on the ones you don't want to miss. You can also right-click a notification in the feed and turn on **Pop-ups that stay** for its app.
2. Under **How long they stay**, choose **15 seconds**, **1 minute** or **Until closed** (the default). The time runs only while a pop-up can be seen, and stands still while the pointer is on the pop-ups or you write a reply.

- The pop-up has what the notification has: its action buttons, **Reply**, **Copy code** for a one-time code, its picture and its progress. Clicking it opens the notification, as with the system's. Closing it with the cross clears the notification on the phone too. When its time is up it just goes, and the notification stays in the feed. If the notification goes while you write a reply, the pop-up stays with your text, so you can copy it, until you close it.
- Up to four show at a time, the newest first, in a corner of the main screen where the system doesn't show its own. More wait and are counted below, next to **Clear all**, which clears them all here and on the phone, with **Undo** in the feed.
- They wait, unseen, while the PC is locked, while its Do Not Disturb (Focus assist on Windows 10) is on, while a game, film or presentation is full screen, and while pop-ups are paused. They show afterwards.
- An app's rule, **Quiet while this PC is locked**, **Follow the phone's Do Not Disturb**, **Notification sound** and **Hide from screen sharing** apply to them as to the system's. Nothing of them shows on the lock screen. A notification that's silent on the phone goes to the system's list without a pop-up.
- They never take the keyboard from what you're typing in. To go to them without a mouse, open the Command palette and run **Go to the pop-ups**: `Tab` moves between them, `Enter` opens, `Delete` clears and `Esc` goes back. Screen readers read each new one out.
- On Linux they work on X11 and on Wayland desktops with layer-shell, such as KDE Plasma, Sway, Hyprland and Niri. GNOME on Wayland doesn't let an app place a window, so the system's are used there and Settings says so. On Wayland only Hyprland says when an app is full screen. Elsewhere a full-screen window covers the pop-ups: you hear their sound, their time stands still and they show afterwards. NectarLink reads Do Not Disturb from KDE Plasma, GNOME, Xfce, dunst, mako (a mode called `do-not-disturb` or `dnd`) and SwayNotificationCenter; another notification program's isn't noticed.
- They aren't on macOS, which doesn't tell NectarLink when Do Not Disturb is on. To make the system's stay there, change NectarLink's alert style in **System Settings › Notifications**.

### Notifications on a Mac

On a Mac, phone notifications are Mac notifications, with the phone app's icon or the sender's picture beside them, and they follow Focus like any app's.

- Hover a notification for the phone's action buttons and **Reply** (macOS may put them under **Options**). Clearing one in Notification Center clears it on the phone too.
- Progress, like a download or a delivery, updates the same notification in Notification Center without popping up again.
- macOS asks once, the first time NectarLink shows one. If you choose **Don't Allow**, NectarLink shows none (they're still in the feed), and Home and **Notifications** say so, with **Turn on** to open **System Settings › Notifications**.
- Until you've answered, and when NectarLink isn't run as an app (built from source and started from a terminal), notifications are plain ones without buttons.
- With `Nectar Island`'s **Notifications** on as a floating pill, a new notification shows in the pill instead of as a notification; in the menu bar, notifications stay notifications.

### One-Time Verification Codes (OTPs)

When an incoming notification or SMS contains a 4-to-8-digit one-time verification code:

<p align="center">
  <img src="images/notifications-otp.png" alt="One-time verification code detected with a Copy code button" width="760">
</p>

1. NectarLink extracts the verification code locally on your device and adds a prominent **Copy code (`123456`)** button to both the Windows notification popup and the notification card on Home.
2. If you turn on **Copy one-time codes** in **Settings › Clipboard**, NectarLink copies the verification code to your PC clipboard automatically as soon as it arrives and shows a brief confirmation banner so you can press `Ctrl+V` straight into your browser. After 45 seconds the code comes off the clipboard again, unless anything was copied meanwhile, the same code included; turn off **Clear copied codes** to keep it there.
   - On Windows, the **Type latest code** shortcut (**Settings › Shortcuts and rules**, off by default) types the newest code from the last 2 minutes straight into the field you're in, without using the clipboard at all.
3. One-time verification codes are never written to your clipboard history or `Timeline`, and copying an OTP on your PC never loops it back to the phone.

### Viewing Dismissed Notification History

If you accidentally swipe away an alert on your phone or want to check a notification from earlier in the day:

1. In the **Notifications** card on PC Home, click **History** (the clock). It shows once something was dismissed.
2. NectarLink displays dismissed notifications from the last day by default (longer if you choose, see below), with a search by app or text.
3. You can clear the history at any time, turn it off, or choose how long it stays (1 day to 30 days) in **Settings › Storage and privacy**.

### Forwarding PC Notifications to Your Phone (Optional)

To get alerts from your PC on your phone, open **Settings › Notifications** on the PC and turn on **Forward PC notifications**. It's **off by default**. What it sends depends on the PC:

- **Linux**: other apps' desktop notifications, such as calendar reminders or chat messages, read from the session's notification service. NectarLink's own notifications and passing ones (like volume changes) are left out.
- **Windows and macOS**: only your automations' alerts. When a rule in **Settings › Shortcuts and rules** runs, the phone shows what ran and why for about 10 seconds. Other apps' notifications aren't read on these systems yet.

They arrive on connected phones in the **PC notifications** channel.

### An iPhone's Notifications

An iPhone lets no app read its notifications, but it gives them to a computer it's paired with over
Bluetooth. **iPhone over Bluetooth (Preview)** uses that on Windows and Linux, with no app open on
the iPhone. It's off until you set it up, which takes about five minutes:

1. On the PC, open **Settings › Devices** and press **Set up** under your iPhone.
2. On the iPhone, open **Settings › Bluetooth** and leave that page open. Press **Find the iPhone** on
   the PC, choose it, and check that both show the same number.
3. On the iPhone, tap the **ⓘ** next to the PC and turn on **Share System Notifications**.
4. In the iPhone's **Settings › Notifications**, set **Show Previews** to **Always**. Otherwise a locked
   iPhone keeps the words to itself.

You then see its notifications, clear them on both sides, answer or decline a call, control what
plays and see the battery level. The rules for each app, pop-ups, codes and history work as with any
phone.

**Texts, contacts and recent calls** has a switch of its own on the same page, off until you turn it
on. The iPhone's recent texts are then in **Messages**, where you can answer them or write a new one,
and its calls and contacts in **Calls**. On the iPhone, turn on what it shows for this PC under
**Settings › Bluetooth › ⓘ**. Group texts, pictures and older texts stay on the iPhone.

On Linux with PipeWire 1.4 or later there's **Calls through this PC** as well, off until you turn it
on: dial, answer and talk through the PC's speakers and microphone. The iPhone's calls then sound on
the PC whenever it's in range.

What Bluetooth doesn't give: replies to notifications, pictures, and a call's sound elsewhere, which stays on
the iPhone. It reaches about a room or two. What came and went while the iPhone was away is never
seen. If Phone Link is running, it may interrupt the connection: the setup page says so.

### Holding Notifications While You're Away from the PC

Your phone can keep its notifications from a PC while you're away from it, so they don't pop up on a screen nobody is watching. It's set on the phone, for each PC:

1. In NectarLink on the phone, open **Settings** and tap the PC under **Your devices**.
2. Under **When you're away from <PC>**, turn on **Hide notifications while I'm away**.
3. Pick **How near**:
   - **In the same room**: the phone listens for the PC's Bluetooth signal. Needs Android 12 or newer, the **Nearby devices** permission, and a PC that can send the signal (Windows, Linux with BlueZ, or a Mac).
   - **On the same network**: near while the phone reaches the PC on your local network or a USB cable. Works on any phone and PC.
   - **At the desk**: like the same room, but closer. Tap **Measure where I sit** with the phone where you usually keep it.

While you're away, the PC's Home says **Notifications held while <phone> is away**, and pop-ups already on screen go. New texts, calls and photos stay on the phone the same way: the PC still shows older ones. Nothing is lost: when you're back, the feed, **Messages**, **Calls** and **Photos** fill in with what's on the phone, without pop-ups.

The other switch there, **Mirroring and control only while I'm near**, also covers photos, sending texts and calling from the PC. If the phone **can't tell** whether it's near (Bluetooth off on the phone, no permission, or the PC isn't sending its signal), it counts as away and says why on both devices. **I'm at <PC>** on the phone counts as near for an hour.

On the PC, **Settings › Notifications › Don't receive while your phone is away** shows what the phone is set to. Only the phone can change it; **Ask on phone** opens the setting there.

## What the Options Do

All notification settings live in **Settings › Notifications** (and **Settings › Clipboard** / **Settings › Storage and privacy**) on the PC:

- **Follow the phone's Do Not Disturb** (`Settings › Notifications`, default: **Off**): When turned on, your PC silences popup toasts whenever your phone is in Do Not Disturb mode. Notifications still arrive quietly in the NectarLink feed so you can read them when you want. Incoming calls (phone calls and calls in apps like Telegram) follow your phone the same way: a call your phone's Do Not Disturb lets through, such as a starred contact or a repeat caller if you allow those, still pops up on the PC, and the rest only show on Home and in your missed calls.
- **Badge counts** (`Settings › Notifications`, default: **New since you looked**): What the badge on **Notifications** in the left rail counts. **New since you looked** counts what came since you last opened **Notifications** or a notification; **Everything on the phone** counts every notification still on the phone that you can clear.
- **Keep pop-ups paused after a restart** (`Settings › Notifications`, default: **Off**): **Pause pop-ups** on Home normally lasts until NectarLink quits. With this on, it stays paused through restarts until you press **Resume pop-ups**.
- **Media during notification sounds** (`Settings › Notifications`, default: **Nothing**): When a notification makes a sound on your phone, music or video playing on the PC pauses (**Pause**) or its volume goes down to a quarter (**Lower the volume**), and comes back a moment after the last sound. The phone only says so for notifications that really made a sound: not silent ones, not ones Do Not Disturb holds back, and not while the ringer is on vibrate or silent. During a call, **Media during calls** decides instead. The PC only does it for notifications it would pop up, so an app set to **No pop-ups** (or **Not when open on PC** while it's open), paused pop-ups and **Quiet while this PC is locked** leave the media alone. Needs Android 10 or later on the phone.
- **Forward PC notifications** (`Settings › Notifications`, default: **Off**): Sends the PC's alerts to connected phones. On Linux that's other apps' notifications; on Windows and macOS only your automations' alerts (see above).
- **Disconnect alerts** (`Settings › Notifications`, default: **Off**): Shows a notification on this PC when a connected phone disconnects and stays disconnected for 5 seconds, so brief reconnect blips and quitting NectarLink stay quiet. Reconnecting clears the notification.
- **Quiet hours** (`Settings › Notifications`): Opens Windows **System › Notifications** settings so you can configure automatic Focus / Do Not Disturb schedules on Windows 11.
- **Per-app notification rules** (`Settings › Notifications`): Every phone app that has sent at least one notification appears in an alphabetical list with its icon and a selector:
  - **Show** (default): Shows a Windows popup toast and lists the alert in the NectarLink feed.
  - **No pop-ups**: Suppresses Windows popup toasts for that app while keeping its notifications visible inside the NectarLink feed.
  - **Not when open on PC**: No pop-up and no sound while that app is also open on this PC, in the tray included, so you don't get each message twice. When it isn't open, its notifications pop up as with **Show**. They're in the feed and the history either way, and calls and one-time codes still come through. It's there for apps NectarLink can recognize on this kind of PC: WhatsApp, Telegram, Signal, Discord, Slack, Teams, Outlook, Thunderbird, Zoom, WeChat, QQ, LINE, KakaoTalk, Viber and Element. On Linux that leaves out WhatsApp, Outlook, LINE and KakaoTalk, and on a Mac KakaoTalk. NectarLink can't tell when you use an app's website in a browser, such as WhatsApp Web, so its notifications pop up then.
  - **Hide**: Completely blocks notifications from that app on your PC. The phone keeps them to itself: they aren't sent to this PC at all, nor are that app's chats.
  - Each app shows its icon from the last notification it sent, kept on the PC between runs, or its first letter until one arrives.
  - To take an app off the list (one you uninstalled, say), right-click it, or press and hold on a touch screen, and choose **Remove from list**. From the keyboard, Tab to the app and press the Menu key or `Shift+F10`. Its rule goes with it. If it sends a notification again, it comes back as a new entry set to **Show**. Unpairing a phone takes the apps only that phone sent off the list by itself; one you set to anything but **Show** stays, so your choice also counts for your next phone.
- **Copy one-time codes** (`Settings › Clipboard`, default: **Off**): Automatically copies detected verification codes from incoming notifications and SMS messages to the PC clipboard.
- **Clear copied codes** (`Settings › Clipboard`, default: **On**): Takes an automatically copied code off the clipboard after 45 seconds, if nothing was copied since. On Linux this needs a Wayland desktop that lets apps use the clipboard in the background, such as GNOME, KDE Plasma or Sway; elsewhere the code stays.
- **Type latest code** (`Settings › Shortcuts and rules`, default: **Off**, Windows): A shortcut that types the newest code from the last 2 minutes into the focused field.
- **Notification history** (`Settings › Storage and privacy`, default: **On**): Keeps dismissed phone notifications on the PC. Includes a one-click **Clear** button.
- **Keep notification history for** (`Settings › Storage and privacy`, default: **1 day**): 1 day, 3 days, 1 week or 30 days. Up to 300 alerts a day are kept, at most 3,000.

## Data and Privacy

- **Where data travels**: Notification payloads, app icons, and inline images travel directly between your phone and PC over your end-to-end encrypted QUIC session.
- **Where data stays**: Active notifications are held in memory while current (up to 200 active notifications). If **Notification history** is enabled on the PC, dismissed notifications are kept in `%LOCALAPPDATA%\Nectarlink\notification-history.enc`, encrypted, for as long as you chose to keep history (a day by default), then automatically purged. Your per-app rules are in `notification-rules.json`, as plain settings. Pictures from notifications are encrypted too, and go when the app quits. While a system pop-up shows a picture, the system reads a plain copy of it, which goes with the pop-up. No notification history is duplicated on the phone.
- **OTP protection**: Notifications containing one-time verification codes are excluded from clipboard history and `Timeline` storage. Neither the Android app nor the `Elevated` shell helper ever logs notification text to `logcat` or disk logs.

## Limits

- **Android 15+ Enhanced Confirmation Mode (`RECEIVE_SENSITIVE_NOTIFICATIONS`)**: Starting in Android 15, the operating system redacts the text of notifications that appear to contain two-factor authentication codes from untrusted notification listeners. To receive sensitive notification text and OTPs on Android 15 and newer, turn on the `Elevated` power level; NectarLink's shell helper automatically grants `RECEIVE_SENSITIVE_NOTIFICATIONS` to NectarLink, and turning Elevated off gives it back. Not in the Google Play build.
- **OEM Background Restrictions**: If your phone manufacturer puts NectarLink to sleep in the background, notifications may be delayed until you wake the phone screen. Follow the per-OEM steps in [Troubleshooting](troubleshooting.md) to set NectarLink's battery usage to **Unrestricted**.
- **Chat App History**: Notification mirroring captures alerts that arrive while your phone and PC are connected (or recently active in the phone's shade). Full historical message databases for third-party encrypted chat apps (such as Signal or WhatsApp) are sandboxed by Android and cannot be read retroactively.
