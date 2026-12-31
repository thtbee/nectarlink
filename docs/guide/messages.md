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
   - **Unified Conversations** capture incoming messages from chat apps that use Android's `MessagingStyle` notification format (such as Google Messages RCS, WhatsApp, Telegram, Signal, Discord, and Slack). Each thread badge shows which app it belongs to. Texts that are under SMS already aren't shown a second time under Google Messages or your phone's other SMS app. A conversation there with RCS messages in it shows on its own, with all its messages, since RCS isn't in the phone's SMS list. You can hide third-party chat apps from Messages in **Settings › Messages › Show chat apps in Messages** (keeping SMS, RCS from your phone's SMS app, and all notifications).
3. When chat apps are present, chips at the top of the list filter conversations by app. The search box filters conversations by contact name, phone number, app, or latest text, and your phone looks through all its texts for the words, however old: they show under **Messages**, and a click opens the conversation at that one. Chinese names match their pinyin too (`zs` or `zhangsan` for 张三).
4. Scroll down for older conversations: the list goes on until your phone's first one.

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
4. **From the phone**: Click the attachment icon and choose **From the phone**. A picker opens with two tabs: **Photos** shows the phone's gallery, newest first, with thumbnails (videos are left out), and **Files** browses the phone's folders (click a folder to open it, the arrow goes up one level). Click a photo or file to bring it to the PC and attach it (one from **Files** waits up to a minute if the phone goes away meanwhile); it's staged exactly like a file picked from the PC, and the copy made on the PC is deleted once it's staged. Only pictures and voice notes can be attached (a picture too big for a message is shrunk to fit, as is one picked from the PC), so other files in **Files** are dimmed. The entry appears only when the phone shares photos (**Photos** toggle on, photos permission given, and **Files** toggle on for transfers) or its storage (**Show the phone in File Explorer** on in PC **Settings › Files**, and files access given on the phone); a tab the phone doesn't offer yet says what turns it on.
5. A thumbnail preview appears above the text box. Add an optional caption and press **Enter** to send the image as an MMS through your phone's cellular connection.

### Archiving, Deleting, Marking Read or Unread, and Selecting

Right-click a conversation (or press and hold on a touch screen) for what you can do with it. A message has its own menu, and so does the open conversation: the **More** button at the top right.

| Action | What it does |
| :--- | :--- |
| **Mark as read** | Offered instead of **Mark as unread** when the conversation has something new to read. It marks it read on the PC as **Mark all as read** does (see below), and with **Sync read state with the phone** on, the phone is asked to mark its texts read too. |
| **Mark as unread** | Marks the conversation unread (shown bold, with no badge) until you open it, and on the phone too when the phone allows it and **Sync read state with the phone** is on (see below). For a message, or several selected (**Mark 3 messages as unread**), it marks those messages unread (on the phone too, as below) and takes you back to the list. The open conversation always offers this one: you're reading it. |
| **Archive** | Moves the conversation to **Archived**, above the list. Only on this PC: the phone keeps it as it is. An archived conversation still counts in the badge on **Messages** and on Home, and its new texts still notify you. |
| **Unarchive** | Puts an archived conversation back in the list. |
| **Delete** | Asks first. On a phone that can delete texts (see below) you choose **Delete here and on the phone** or **Remove from this PC only**; otherwise it **Removes it from this PC. It stays on your phone.** |
| **Copy text** | Copies a message's text (several, oldest first, one per line, when more are selected). |

**Archived (2)** above the list opens and folds the archived conversations: click it, or press **Tab** to reach it and **Enter** or **Space**. Search finds archived conversations too, and a new text leaves one archived. Folded, they're left out of **Ctrl+A** and **Shift+click**, so nothing you can't see gets selected. The label is bold while one of them is unread.

**Mark all as read** (the check mark next to **Refresh** above the list) marks every conversation the list shows read on the PC, archived ones included: all of them, or only SMS or one app's chats when a filter is picked. It's dimmed while it has nothing to change. With **Sync read state with the phone** on, the phone is asked to mark those texts read too; with it off, a conversation the phone still calls unread stays bold.

**Select** (the check button above the list, and at the top of an open conversation) lets you choose several: **Ctrl+click** (**Cmd+click** on a Mac) toggles one, **Shift+click** selects everything from the last one you clicked, and once something is selected a plain click toggles too. **Ctrl+A** (**Cmd+A**) selects all, and **Esc** lets go. A toolbar shows how many are selected and offers what applies: for conversations **Mark as unread**, **Archive** (or **Unarchive** when all of them are archived; neither for a mix) and **Delete**; for messages **Copy text**, **Mark as unread** and **Delete**. Right-click on one that is part of the selection to act on the whole selection.

**On the phone too, with `Elevated`.** Android lets only the default messaging app change the phone's messages, but with the `Elevated` helper running NectarLink can do these there as well:

- **Mark as unread** marks the conversation's latest received text unread on the phone, or each received message you chose. Only with **Sync read state with the phone** on (it's off by default); with it off, it stays on this PC. Some messaging apps keep their own read state and don't follow, AOSP Messaging for one.
- **Delete** asks every time: **Delete here and on the phone** (it can't be undone) or **Remove from this PC only**. **Cancel** deletes nothing. A conversation is deleted on the phone only up to the newest text the PC showed, so a text that just arrived stays. Conversations from chat apps aren't in the phone's messages, so they're only removed from the PC.
- If the phone couldn't delete, NectarLink says **Couldn't delete on the phone** and why, and still removes it from this PC.

In the conversation list, the **badge** counts new texts, the ones the phone has a notification for. A conversation that is only unread, left so on the phone or marked here, is shown **bold** with no badge. The number on **Messages** in the sidebar is how many conversations have a badge, and opening one takes one off. Tools that use the [local API](../api.md) get the same numbers.

What NectarLink keeps on this PC:

- A conversation you delete from the PC is hidden up to its latest message. **A text that arrives later brings it back**, with only the messages that are newer, in the list even if it was archived. A message you delete stays hidden when the list is read again.
- Deleted conversations don't count in the badge on **Messages** or on Home, and neither does one you marked unread: it's only shown bold, like on the phone. Archived conversations do count.
- A conversation from a chat app (a **Unified Conversation**) is also removed from the PC's own copy of it, when deleted. If the app sends the same messages again in a later notification, they stay hidden.
- Marks are kept per phone, encrypted in `messages-local.enc` in NectarLink's data folder, and are dropped when you unpair the phone. **Clear** next to **Cached messages** doesn't remove them. **Clear everything…** does: text conversations you deleted only on this PC then show again, and archived ones are back in the list. While another program holds the file, NectarLink leaves it as it is and saves once it can read it again.

### Looking at a Picture

Click a picture in a conversation to see it whole. **Copy image** puts it on the PC clipboard, **Save as…** asks where to save it (starting in your Pictures folder), **Share** opens the system's share sheet (on Windows and on a Mac; Linux has none, so the button isn't there) and **Open externally** opens it in your picture viewer. Pictures in a conversation show cropped to a frame of one size, so the conversation doesn't move as they load.

### Starting a New Conversation

1. Click the **New message** button at the top of the conversation list.
2. Type a contact's name or phone number in the **To:** field. NectarLink searches your phone's synced contacts as you type, showing matching names, phone numbers, and contact avatars. A number matches however it's written: `06 12`, `0612` and `+33 6 12` all find `+33 6 12 34 56 78`. The Mac's Contacts (see **Also use the Mac's Contacts** below) are in the same list.
3. Click a contact (or finish typing a phone number), write your message in the composer, and press **Enter**.

To text several people, add each one in **To:**: pick them from the suggestions, or type a number and press **Enter** or a comma. Remove one with the button on its chip, or with **Backspace**. Two or more people get one group text (MMS), up to 20, so everyone sees the replies. Replies in a group conversation go to the whole group the same way. Group texts need NectarLink 0.1.7 or later on the phone; with an older one, **To:** takes one person and group conversations can't be answered from the PC.

A text to someone new that couldn't be sent comes back to the box, with who it's to. If you're writing something else by then, it waits above the conversations as **Not sent**. A reply that couldn't be sent does the same once you pick another phone or close the window; one to a chat app stays in its conversation, marked **Not sent**. If the SIM it was for is no longer in the phone, NectarLink says so, and it goes out on another only when you send it again. If the phone went away before it answered, your text may have gone out: it says **Check on the phone**, and goes away by itself once the phone's messages show it. A new text you leave for another conversation, or for someone else, waits there too, as a **Draft**. Click one to go on with it, or **Delete** it. They stay until you quit NectarLink.

### Texting from a Link (Linux)

On Linux, NectarLink can be the app that opens text links. Click an `sms:` link on a web page or in another app and **Messages** opens with a new text to that number, or with your conversation with it if you have one. Text the link carries (`sms:+15105550101?body=See%20you`) is in the box; nothing goes out until you send it, and something you'd already typed there stays as it is. A link to several numbers starts a group text. `smsto:` links work the same way.

To make NectarLink the app for text links:

- **GNOME**: open **Settings › Apps › Default Apps** and pick **NectarLink** for SMS.
- **Any desktop**: run `xdg-mime default nectarlink.desktop x-scheme-handler/sms` (and the same with `x-scheme-handler/smsto`).

The text starts on the phone you have open in NectarLink when that phone can text from the PC, or else on one that can, a connected one first. If none can, NectarLink opens and says so. A link NectarLink can't read whole, such as one with letters or extra settings in the number, is ignored.

### One-Time Codes

When an SMS or chat message contains a verification code, NectarLink displays a **Copy code** button right inside the message bubble (and copies it automatically if **Copy one-time codes** is turned on in **Settings › Clipboard**). A code copied automatically comes off the clipboard after 45 seconds unless anything was copied since (**Clear copied codes**). On Windows, the **Type latest code** shortcut types the newest code into the field you're in instead (see [Notifications](notifications.md)).

### Backing Up Texts and Calls

Your PC can keep a copy of your phone's texts, picture messages and call history. It only reads them: nothing on the phone is changed or deleted. It's off until you turn it on on both devices:

1. On the PC, turn on **Back up texts and calls** for the phone in **Settings › Messages**.
2. On the phone, open **Settings**, tap the PC, and turn on **Backup › Back up texts and calls on this PC**.

The first backup reads everything, which can take a few minutes on a phone with years of texts. After that the PC backs up once a day while the phone is connected. Each backup reads the phone's whole lists again but keeps only what's new, and fetches pictures only for new picture messages. **Back up now** in **Settings › Messages › Texts and calls backup** runs one straight away. If a backup can't finish, the PC tries again after an hour, then less often each time, up to once a day. Texts, picture messages and call history are backed up separately, so one that fails doesn't hold up the others. A picture message whose picture the phone can't read is kept without that picture.

The backup needs the same phone permissions as showing your texts and calls on the PC (**Text from your PC** and the call log). If one is missing, the PC says what it left out. Texts also need **Messages** on, and the call history **Calls**, on both devices.

**Save as file** writes the whole backup to one JSON file wherever you choose, with pictures and other attachments in it. Every field Android keeps for a text or call is there, so the file is useful to other tools too. That file isn't encrypted: keep it somewhere safe. The format is in [the backup protocol](../protocol/backup.md#4-saving-as-a-file).

**Delete** removes the backup from this PC for good, after you confirm, and turns **Back up texts and calls** off for that phone so the next backup doesn't copy it all again. The phone keeps its own texts and calls.

Only this PC can open the backup, and on Windows and a Mac only under your account. After a reset, or on a new PC, it can't be read any more, also not from a copy of its file. For one that lasts, use **Save as file** now and then and keep that file elsewhere.

A backup stays on the PC when you unpair its phone. **Settings › Messages › Texts and calls backup** still lists it, under the phone's name, with **Save as file** and **Delete**.

### Backing Up Contacts

Your PC can also keep your phone's contacts as a standard vCard file (`.vcf`), which other address books can import. It's separate from the texts and calls, and off until you turn it on on both devices:

1. On the PC, turn on **Back up contacts** for the phone in **Settings › Messages**.
2. On the phone, open **Settings**, tap the PC, and turn on **Backup › Back up contacts on this PC**.

The PC checks once a day while the phone is connected, and when you click **Back up now** in **Settings › Messages › Contacts backup**. The file goes to `Documents\NectarLink\<phone>\Contacts <date>.vcf`; **Show in folder** opens it. While nothing changed, no file is written. When something did, the PC saves a new file and keeps the newest five, so contacts deleted on the phone by mistake are still in an earlier one.

A person who is in several accounts (Google, WhatsApp, the SIM) is one contact in the file, as in the phone's Contacts app. Photos are the small ones Android keeps with a contact. It needs **Contacts** on for the phone, and the contacts permission on the phone.

The files aren't encrypted, and if your Documents folder syncs to a cloud such as OneDrive, so do they. Turning the backup off or unpairing the phone leaves them where they are.

To put contacts back, open a file on the phone with its Contacts app: NectarLink itself only reads contacts and never adds or changes one.

## What the Options Do

- **Messages toggle** (`Settings › Messages` on PC, **On** by default): Allows this phone and PC to sync SMS/MMS conversations, Unified Conversations, and outgoing replies.
- **Contacts toggle** (`Settings › Calls` on PC, **On** by default): Syncs contact names, phone numbers, and avatars so threads display people's names instead of raw numbers.
- **Also use the Mac's Contacts** (`Settings › Calls` on a Mac, see [Calls](calls.md#what-the-options-do)): Adds the Mac's Contacts to the people a new message suggests, and names conversations the phone has no name for.
- **Sync read state with the phone** (`Settings › Messages` on PC, **Off** by default; was **Mark texts read on the phone**): Marks an SMS conversation read on the phone as well when you read it on the PC, through its messaging app's own **Mark as read** notification button (and, with `Elevated`, in the phone's messages).
- **Show chat apps in Messages** (`Settings › Messages` on PC, **On** by default): Includes Unified Conversations from third-party messaging apps alongside SMS in **Messages**. When turned off, SMS and RCS conversations from your phone's SMS app stay in **Messages**, and notifications from chat apps keep arriving as usual.
- **Copy one-time codes** (`Settings › Clipboard` on PC, **Off** by default): Copies verification codes from incoming SMS messages to the PC clipboard automatically.
- **Archive, delete, and mark read or unread** (right-click a conversation, or **Select**, see [Archiving, Deleting, Marking Read or Unread, and Selecting](#archiving-deleting-marking-read-or-unread-and-selecting)): Delete and mark unread are on this PC, and on the phone too when it offers it (`Elevated`) and you choose it (for delete, each time; for mark unread, with **Sync read state with the phone** on). Mark as read reaches the phone with **Sync read state with the phone** on, as **Mark all as read** does. Archive is only on this PC: Android has no way for another app to archive a conversation.
- **Back up texts and calls** (`Settings › Messages` on PC and the PC's page in **Settings** on the phone, **Off** by default on both): Keeps an encrypted, read-only copy of the phone's texts, picture messages and call history on this PC (see [Backing Up Texts and Calls](#backing-up-texts-and-calls)).
- **Back up contacts** (`Settings › Messages` on PC and the PC's page in **Settings** on the phone, **Off** by default on both): Keeps the phone's contacts as a vCard file on this PC (see [Backing Up Contacts](#backing-up-contacts)).
- **Cached messages** (`Settings › Storage and privacy` on PC and `Settings › Storage and privacy` on Android): Shows how many chat threads, messages, and MMS attachment bytes are cached locally, with a **Clear** button to wipe the local cache at any time.

## Data and Privacy

- **Where data travels**: SMS threads, MMS attachments, contact records, and Unified Conversation messages are transmitted directly between your phone and PC over your end-to-end encrypted QUIC connection.
- **Where data stays**:
  - On your **phone**, SMS and MMS messages live in Android's system telephony provider (`content://sms` and `content://mms`). Temporary staging files used when building or receiving MMS attachments are stored in the app's private cache and deleted automatically within 5 minutes.
  - On your **PC**, Unified Conversations (`MessagingStyle` chat threads) are cached in your local SQLite database (`%LOCALAPPDATA%\Nectarlink\nectarlink.db` in `chat_threads` and `chat_messages`) and MMS pictures, voice notes and people's photos are stored in `%LOCALAPPDATA%\Nectarlink\cache\images\` so conversations open without delay. Chats from other apps' notifications are encrypted in the database; the files in `cache\images\` aren't. After **90 days** they're deleted, the next time NectarLink starts or its window closes, and fetched again if you open that conversation. Clicking **Clear** next to **Cached messages** in **Settings › Storage and privacy** removes all locally cached messages and attachments on the PC without deleting any texts on your phone.

- **Texts and calls backup**: Kept in `texts-backup\<phone id>.db` in the app's data folder (`%LOCALAPPDATA%\Nectarlink` on Windows). Each text, call and attachment is encrypted on its own (AES-256-GCM) with a key that **Windows DPAPI** or the **macOS Keychain** protects for your account. On Linux your keyring protects it if you turned on **This PC's key**; otherwise only file permissions protect the backup, as with clipboard history. The backup stays when you unpair the phone, until you delete it. Uninstalling NectarLink on Windows deletes it too, so use **Save as file** first if you want to keep it. A file made with **Save as file** isn't encrypted.
- **Contacts backup**: Kept as vCard files in `Documents\NectarLink\<phone>`, not encrypted. The newest five stay until you delete them, also after you unpair the phone.

## Limits

- **The backup is read-only.** It can't put texts back on a phone yet: Android lets only the default messaging app write them. A saved file keeps every field so that's possible later.
- **The contacts backup is read-only too.** NectarLink only asks Android to read contacts, so it can't restore them; the phone's own Contacts app can import the file.
- **RCS chats aren't in the backup.** Google Messages keeps them to itself, as it does from every other app.

- **Archive is only on this PC, and so are delete and mark unread** unless the phone does them too (see above). What is only on the PC hides what the phone lists rather than removes it: if you unpair and pair again, everything is back.
- **Changing the phone's messages needs `Elevated`, and not every phone allows it.** NectarLink reads the change back, so a phone that ignores it shows **Couldn't delete on the phone** rather than saying it's done.
- **Chat App Reply Window (`RemoteInput`)**: Unified Conversations from third-party apps (such as WhatsApp, Signal, or Telegram) rely on the `RemoteInput` action attached to that app's notification on Android. You can reply to a chat app conversation as long as its notification (or session action) remains active on the phone, and you cannot start a brand-new WhatsApp or Signal thread with someone who has not messaged you first.
- **RCS Messages in Google Messages**: Android does not expose a public third-party API for reading or sending RCS messages directly through the database. RCS messages that arrive while connected appear as Unified Conversations via `MessagingStyle` notifications (supporting inline text replies), whereas messages you initiate from the **New message** composer are sent as standard SMS or MMS.
- **Searching texts and older conversations need the phone.** It looks through its own messages, and nothing is copied to the PC for it, so it has to be connected. With an older NectarLink on the phone, the list ends after the latest 60 conversations and the search only finds names and latest texts. Chats from notifications (WhatsApp, Signal, RCS) are found by name and latest message.
- **Names come from your phone's contacts.** A number is matched however it's written (with or without the country code), work-profile contacts count where your phone lets them show, and a sender that is a name (such as a bank's) shows that name. Short codes and numbers that aren't saved as contacts show as numbers, even where your messaging app shows a business name it gets from elsewhere.
- **Carrier MMS Size Limits**: Outgoing MMS pictures are compressed automatically to fit standard carrier MMS limits (typically 600 KB to 1.2 MB depending on your mobile operator). For full-resolution photo transfers, use [Photos](photos.md) or [Files and Transfers](files-and-transfers.md).
