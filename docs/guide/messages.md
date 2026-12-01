# Messages

The **Messages** page on your PC brings together your phone's SMS and MMS text threads alongside **Unified Conversations** from RCS, WhatsApp, Telegram, Signal, and other messaging apps. You can read threads, search contacts, send texts and image attachments, and copy verification codes from one inbox.

<p align="center">
  <img src="images/messages-inbox.png" alt="Messages page on Windows showing SMS threads and Unified Conversations from chat apps" width="760">
</p>

## What You Need

| Requirement | Details |
| :--- | :--- |
| **Android Permissions** | **Text from your PC** (`READ_SMS`, `SEND_SMS`, `RECEIVE_SMS`) for SMS and MMS threads; **Contacts on your PC** (`READ_CONTACTS`) to show contact names and photos; **Show notifications on your PC** (Notification access) for Unified Conversations from third-party chat apps. |
| **Android Power Level** | `Standard` (all messaging features work without `Assist` or `Elevated`). |
| **Per-Device Toggles** | **Messages** and **Contacts** (both enabled by default, in **Settings › Messages** and **Settings › Calls** on the PC). |
| **Network** | Local network, USB cable, or **Connect over mobile data**. |

## Step-by-Step Use

### Reading SMS, MMS, and Chat App Threads

1. Click **Messages** in the left navigation bar on your PC.
2. The left pane lists your conversations ordered by most recent activity:
   - **SMS and MMS threads** are synced directly from your phone's system telephony database, including group MMS conversations and inline picture attachments.
   - **Unified Conversations** capture incoming messages from chat apps that use Android's `MessagingStyle` notification format (such as Google Messages RCS, WhatsApp, Telegram, Signal, Discord, and Slack). Each thread badge shows which app it belongs to. NectarLink automatically deduplicates SMS notifications against the system SMS provider so texts never appear twice. You can hide third-party chat apps from Messages in **Settings › Messages › Show chat apps in Messages** (keeping SMS, RCS from your phone's SMS app, and all notifications).
3. When chat apps are present, chips at the top of the list filter conversations by app. The search box filters threads by contact name, phone number, app, or message text. Chinese names match their pinyin too (`zs` or `zhangsan` for 张三).

### Sending Texts and Replying to Chat Apps

1. Select any conversation in the list to open its message history on the right. It always opens at the latest message, and so does a message you send. If you scroll up, it keeps your place as new messages arrive. Clicking the notification for a text opens its conversation here (on the right phone) with that message ringed for a moment. Copy a message's text with the copy button that shows beside it when you point at it. What you've read on the PC stops showing as unread there (and stops counting in the badge on **Messages** in the left rail, which counts texts that came in and aren't read on the PC yet), though the phone keeps its own count unless NectarLink is its default SMS app.
2. Click the message composer at the bottom, type your message, and press **Enter** to send (or `Shift+Enter` to insert a new line).
   - In an **SMS/MMS thread**, your phone sends the text through your cellular carrier (automatically splitting long messages into multi-part SMS when needed) and writes the sent message to your phone's SMS database.
   - In a **Unified Conversation** (such as WhatsApp or Signal), your phone sends the reply through that app's active `RemoteInput` notification channel.

### Sending Picture Attachments (MMS)

You can attach images to any SMS/MMS conversation in four ways:

<p align="center">
  <img src="images/messages-mms.png" alt="Previewing a pasted image attachment in the Messages composer before sending as MMS" width="760">
</p>

1. **Paste from clipboard**: Copy any image on your PC and press `Ctrl+V` inside the message composer.
2. **Drag and drop**: Drag a `.png`, `.jpg`, `.webp`, or `.gif` image file from File Explorer or the `Shelf` onto the conversation pane.
3. **Attachment picker**: Click the attachment icon (`+` or paperclip) in the composer and choose **From this computer** to pick an image or voice note file from your PC.
4. **From the phone**: Click the attachment icon and choose **From the phone**. A picker opens with two tabs: **Photos** shows the phone's gallery, newest first, with thumbnails (videos are left out), and **Files** browses the phone's folders (click a folder to open it, the arrow goes up one level). Click a photo or file to bring it to the PC and attach it; it's staged exactly like a file picked from the PC, and the copy made on the PC is deleted once it's staged. Only pictures and voice notes can be attached (a picture too big for a message is shrunk to fit, as is one picked from the PC), so other files in **Files** are dimmed. The entry appears only when the phone shares photos (**Photos** toggle on, photos permission given, and **Files** toggle on for transfers) or its storage (**Phone storage** toggle on and files access given on the phone); a tab the phone doesn't offer yet says what turns it on.
5. A thumbnail preview appears above the text box. Add an optional caption and press **Enter** to send the image as an MMS through your phone's cellular connection.

### Deleting, Marking Unread, and Selecting

Right-click a conversation (or press and hold on a touch screen) for what you can do with it. A message has its own menu, and so does the open conversation: the **More** button at the top right.

| Action | What it does |
| :--- | :--- |
| **Mark as unread** | Marks the conversation unread (shown bold, with no badge) until you open it, and on the phone too when the phone allows it and **Sync read state with the phone** is on (see below). For a message, or several selected (**Mark 3 messages as unread**), it marks those messages unread, on the phone too, and takes you back to the list. |
| **Delete** | Asks first. On a phone that can delete texts (see below) you choose **Delete here and on the phone** or **Remove from this PC only**; otherwise it **Removes it from this PC. It stays on your phone.** |
| **Copy text** | Copies a message's text (several, oldest first, one per line, when more are selected). |

**Mark all as read** (the check mark next to **Refresh** above the list) marks every conversation the list shows read on the PC: all of them, or only SMS or one app's chats when a filter is picked. It's dimmed while nothing is unread. With **Mark texts read on the phone** on, the phone is asked to mark those texts read too.

**Select** (the check button above the list, and at the top of an open conversation) lets you choose several: **Ctrl+click** (**Cmd+click** on a Mac) toggles one, **Shift+click** selects everything from the last one you clicked, and once something is selected a plain click toggles too. **Ctrl+A** (**Cmd+A**) selects all, and **Esc** lets go. A toolbar shows how many are selected and offers what applies: for conversations **Mark as unread** and **Delete**; for messages **Copy text**, **Mark as unread** and **Delete**. Right-click on one that is part of the selection to act on the whole selection.

**Mark as unread, and delete, can reach the phone, in a limited way.** Android lets only the default messaging app change the phone's messages, but NectarLink's `Elevated` helper (the shell's own access, the same one that marks texts read) may change them one at a time. With Elevated running, the phone tells the PC it can:

- **Mark unread on the phone.** **Mark as unread** on a conversation also marks its **latest received text** unread in the phone's messages (only that text: the phone shows the conversation unread with one unread text); on messages, it marks each received one you chose. Only with **Sync read state with the phone** on (it is off by default): with it off, **Mark as unread** stays on this PC and the phone is left alone. Messaging apps keep their own state besides the phone's messages, and some don't follow a change made there: the system's `com.android.messaging` (AOSP Messaging) takes a message's read state from the phone's messages only when the message arrives, never again, so it keeps showing the conversation read. Nothing can tell it otherwise; the phone's messages database does change. The same goes the other way: a conversation you mark unread inside such an app, with nothing written to the phone's messages, can't be seen from the PC.
- **Badge and bold.** In the conversation list, a **badge** with a count is for the new texts the phone has a notification for (it hasn't shown them as seen yet); a conversation that is only left or marked unread (on the phone, or with **Mark as unread** here) is shown **bold** without a badge, like in a messaging app, and stays bold while the phone calls it unread, even if you read it here (turn on **Sync read state with the phone** to clear it there too). The badge on **Messages** and on Home counts the new texts only. A phone that doesn't tell the two apart (an older app) shows a badge for all of them.
- **Delete on the phone.** When the phone can, deleting shows two choices every time: **Delete here and on the phone** (red, **can't be undone**: the texts and picture messages are deleted from the phone's messages, for a conversation or the messages you chose) and **Remove from this PC only** (what happens otherwise). **Cancel** deletes nothing. NectarLink never deletes on the phone without that choice. Without Elevated, or with a phone that doesn't offer it, the dialog is only **Remove from this PC only**, and the phone keeps everything. Conversations from chat apps (Unified Conversations) aren't in the phone's messages, so they are only removed from the PC.
- **If the phone couldn't.** If the phone doesn't answer or refuses the change (some phones' messages don't take writes from the shell, however it is allowed), NectarLink says **Couldn't delete on the phone** with why, in a few words, and the conversation or message is still removed from this PC.

- A conversation you delete from the PC is hidden up to its latest message. **A text that arrives later brings it back**, with only the messages that are newer. A message you delete stays hidden when the list is read again.
- Deleted conversations don't count in the badge on **Messages** or on Home, and neither does one you marked unread: it's only shown bold, like on the phone.
- A conversation from a chat app (a **Unified Conversation**) is also removed from the PC's own copy of it, when deleted. If the app sends the same messages again in a later notification, they stay hidden.
- Marks are kept per phone, in `messages-local.json` in NectarLink's data folder, and are dropped when you unpair the phone. **Clear** next to **Cached messages** doesn't remove them. While another program holds the file, NectarLink leaves it as it is and saves once it can read it again. A damaged file is moved aside to `messages-local.json.bad`.

### Looking at a Picture

Click a picture in a conversation to see it whole. **Copy image** puts it on the PC clipboard, **Save as…** asks where to save it (starting in your Pictures folder), **Share** opens the system's share sheet (on Windows and on a Mac; Linux has none, so the button isn't there) and **Open externally** opens it in your picture viewer. Pictures in a conversation show cropped to a frame of one size, so the conversation doesn't move as they load.

### Starting a New Conversation

1. Click the **New message** button at the top of the conversation list.
2. Type a contact's name or phone number in the **To:** field. NectarLink searches your phone's synced contacts as you type, showing matching names, phone numbers, and contact avatars. A number matches however it's written: `06 12`, `0612` and `+33 6 12` all find `+33 6 12 34 56 78`. The Mac's Contacts (see **Also use the Mac's Contacts** below) are in the same list.
3. Click a contact (or finish typing a phone number), write your message in the composer, and press **Enter**.

To text several people, add each one in **To:**: pick them from the suggestions, or type a number and press **Enter** or a comma. Remove one with the button on its chip, or with **Backspace**. Two or more people get one group text (MMS), up to 20, so everyone sees the replies. Replies in a group conversation go to the whole group the same way. Group texts need NectarLink 0.1.7 or later on the phone; with an older one, **To:** takes one person and group conversations can't be answered from the PC.

### One-Time Codes

When an SMS or chat message contains a verification code, NectarLink displays a **Copy code** button right inside the message bubble (and copies it automatically if **Copy one-time codes** is turned on in **Settings › Clipboard**). A code copied automatically comes off the clipboard after 45 seconds unless anything was copied since (**Clear copied codes**). On Windows, the **Type latest code** shortcut types the newest code into the field you're in instead (see [Notifications](notifications.md)).

## What the Options Do

- **Messages toggle** (`Settings › Messages` on PC, **On** by default): Allows this phone and PC to sync SMS/MMS conversations, Unified Conversations, and outgoing replies.
- **Contacts toggle** (`Settings › Calls` on PC, **On** by default): Syncs contact names, phone numbers, and avatars so threads display people's names instead of raw numbers.
- **Also use the Mac's Contacts** (`Settings › Calls` on a Mac, see [Calls](calls.md#what-the-options-do)): Adds the Mac's Contacts to the people a new message suggests, and names conversations the phone has no name for.
- **Sync read state with the phone** (`Settings › Messages` on PC, **Off** by default; was **Mark texts read on the phone**): Marks an SMS conversation read on the phone as well when you read it on the PC, through its messaging app's own **Mark as read** notification button (and, with `Elevated`, in the phone's messages).
- **Show chat apps in Messages** (`Settings › Messages` on PC, **On** by default): Includes Unified Conversations from third-party messaging apps alongside SMS in **Messages**. When turned off, SMS and RCS conversations from your phone's SMS app stay in **Messages**, and notifications from chat apps keep arriving as usual.
- **Copy one-time codes** (`Settings › Clipboard` on PC, **Off** by default): Copies verification codes from incoming SMS messages to the PC clipboard automatically.
- **Delete and mark unread** (right-click a conversation, or **Select**, see [Deleting, Marking Unread, and Selecting](#deleting-marking-unread-and-selecting)): Both are on this PC, and on the phone too when it offers it (`Elevated`) and you choose it (for delete, each time; for mark unread, with **Sync read state with the phone** on). There is no archive: Android has no way for another app to archive a conversation.
- **Cached messages** (`Settings › Storage and privacy` on PC and `Settings › Features & Data › Data & storage` on Android): Shows how many chat threads, messages, and MMS attachment bytes are cached locally, with a **Clear** button to wipe the local cache at any time.

## Data and Privacy

- **Where data travels**: SMS threads, MMS attachments, contact records, and Unified Conversation messages are transmitted directly between your phone and PC over your end-to-end encrypted QUIC connection.
- **Where data stays**:
  - On your **phone**, SMS and MMS messages live in Android's system telephony provider (`content://sms` and `content://mms`). Temporary staging files used when building or receiving MMS attachments are stored in the app's private cache and deleted automatically within 5 minutes.
  - On your **PC**, Unified Conversations (`MessagingStyle` chat threads) are cached in your local SQLite database (`%LOCALAPPDATA%\Nectarlink\nectarlink.db` in `chat_threads` and `chat_messages`) and MMS image attachments are stored in `%LOCALAPPDATA%\Nectarlink\cache\images\` for up to **90 days** so conversations open without delay. Clicking **Clear** next to **Cached messages** in **Settings › Storage and privacy** removes all locally cached messages and attachments on the PC without deleting any texts on your phone.

## Limits

- **Delete and mark unread are only on this PC** unless the phone does them too (see above). What is only on the PC hides what the phone lists rather than removes it: if you unpair and pair again, everything is back.
- **Deleting or marking unread on the phone needs `Elevated`, and not every phone's messages take it.** The shell may write the phone's messages once it allows itself, and NectarLink reads the change back, so a phone that ignores it is reported as **Couldn't delete on the phone** rather than as done. Marking unread changes the phone's messages; the badge of a messaging app that keeps its own state (Google Messages) may not follow. Neither has been verified on every phone: Android and the maker's changes decide what the shell may do.
- **Chat App Reply Window (`RemoteInput`)**: Unified Conversations from third-party apps (such as WhatsApp, Signal, or Telegram) rely on the `RemoteInput` action attached to that app's notification on Android. You can reply to a chat app conversation as long as its notification (or session action) remains active on the phone, and you cannot start a brand-new WhatsApp or Signal thread with someone who has not messaged you first.
- **RCS Messages in Google Messages**: Android does not expose a public third-party API for reading or sending RCS messages directly through the database. RCS messages that arrive while connected appear as Unified Conversations via `MessagingStyle` notifications (supporting inline text replies), whereas messages you initiate from the **New message** composer are sent as standard SMS or MMS.
- **Carrier MMS Size Limits**: Outgoing MMS pictures are compressed automatically to fit standard carrier MMS limits (typically 600 KB to 1.2 MB depending on your mobile operator). For full-resolution photo transfers, use [Photos](photos.md) or [Files and Transfers](files-and-transfers.md).
