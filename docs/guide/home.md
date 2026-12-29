# Home

Home on the PC shows the phone you picked as a set of cards: the phone itself with Now playing, Quick actions, Phone controls, Type on phone, Notifications, Chat, Timeline and, while a LocalSend device is near, LocalSend nearby. You can put each card where you want it, make it as wide as you like, change its size, hide the ones you don't use and choose what a few of them show.

Three cards show only while something is going on: **Call**, **Webcam** (while the webcam runs) and **Transfers**. They start at the top, across every column, and take no space while there's nothing to show. You can move and resize them like the other cards, but not hide them. While you customize, each one shows faded with what it's for, so you can put it where you want it.

What waits for an offline phone isn't a card: the sync button at the top right shows how many items wait, and a click opens **Waiting to send** (see [Offline Queue](files-and-transfers.md#offline-queue-and-the-waiting-to-send-panel)).

## The phone card

At **Medium** and **Large**, the phone card shows the phone's picture, its name, how it's connected (**Wi-Fi**, **Hotspot** when this PC is on the phone's own hotspot, **USB**, **Bluetooth** or **Away**) and **Disconnect** (while it charges, the picture says how long until it's full), with Now playing on the right: what plays on the phone or this PC, with its controls, or "Nothing playing". When the card is too narrow for both side by side, Now playing goes under the phone. **Large** adds the battery, the signal and when the phone was paired.

While the phone isn't connected, the card says when it was last seen, with **Stop reconnecting** and **Troubleshoot** under it. After **Disconnect** or **Stop reconnecting**, **Reconnect** looks for the phone at once.

At **Small**, the phone card is one row, and Now playing gets a card of its own, in the place it had before, with its own sizes and **Hide when nothing plays**.

### The phone's picture

The phone's screen in the picture shows the theme's colors. To show a picture there instead, go to **Settings › Appearance › Phone picture**:

- **Theme** (the default) keeps the theme's look.
- **Phone's wallpaper** shows each phone's own home-screen wallpaper. The phone sends a small copy when it connects and again when you change its wallpaper. It needs NectarLink 0.1.7 on the phone, and **Photos** on for that phone, on this PC and on the phone. On Android 13 and later the phone needs **All files access** to read its wallpaper; before Android 13 the photos permission is enough. The Google Play version can't read it on Android 13 and later. A live wallpaper keeps the theme's look, and so does one with a style on it (such as **Blur** on OnePlus) when Android gives NectarLink another picture than the one you see. If your lock screen has the same picture, that one is shown, without the style. Under the setting, each phone that can't show its wallpaper says why.
- **Custom image…** lets you pick a picture on this PC. It's cut to a phone screen's shape and shown for every phone.

The battery ring and the text on the screen stay readable on any picture, and a new one fades in.

## Each phone has its own Home

The first time you change a phone's Home, that phone keeps its own layout. A phone you haven't changed uses the default. With two or more phones paired, **Use for all phones** (in the bar you see while customizing) gives every phone the layout you're looking at.

Layouts stay on this PC. They aren't synced to the phone or to other PCs, and unpairing a phone removes its layout, from either side.

## Changing a card from its menu

Right-click anywhere on a card to open its menu; in **Customize**, each card also shows a **…** button at the right of its header. On a touch screen, press and hold the card's header. With the keyboard, press `Shift+F10` or the Menu key while a card has focus.

The menu has what that card can do:

| Item | What it does |
| :--- | :--- |
| **Move up**, **Move down** | Past the card right above or below it. |
| **Move left**, **Move right** | One column over. |
| **Wider**, **Narrower** | One column more or less. A card that's already at the right edge grows to the left. |
| **Small**, **Medium**, **Large** | The sizes the card has, each with what it shows, such as **Large · 8 notifications**. |
| **Hide when nothing plays** | Now playing's own card only (while the phone card is Small). On by default: the card takes no space until something plays on the phone or this PC. |
| **Choose what it shows…** | Quick actions and Phone controls: check the actions or controls you want, and put them in order with **Move up** and **Move down**. At least one stays on. |
| **Hide from Home** | Every card but the phone's and the three cards that show only while something is going on. A message at the bottom of the window offers **Undo**. |
| **Customize Home…** | Opens the editing mode below. |

## Quick actions at each size

- **Small** shows each action as an icon with its name under it, all the same size in one row, like the toggles in Phone controls. A name that doesn't fit takes a second line, then ends in "…". What's running, such as mirroring, the webcam or ringing the phone, is lit. When the card is too narrow for them all, they fold onto a second row instead of scrolling, so every action stays in sight. `Tab` moves between them and `Space` or `Enter` runs one.
- **Medium** shows a tile for each action, with its side action (such as **Send a folder**) in the corner. **Phone as webcam**'s corner button picks the webcam's source and starts it.
- **Large** adds **Open an app** and **Send a folder** as tiles of their own.

## The cards that come and go

- **Call** shows the call on the phone with its controls. It has one size.
- **Webcam** shows the webcam's picture while it runs, with **Stop**, **Open in a window** and the camera's settings. Its source button (such as **Phone camera**) switches to the phone's screen, a window on this PC or a video file without going to Settings. A window or video file shows on every phone's Home. **Small** leaves out the picture.
- **Transfers** shows the files on their way: at **Small** the latest three and how many more there are, at **Medium** all of them.

## Phone controls

Phone controls shows small toggles, all the same size, in the order you chose: the phone's **DND**, **Torch**, **Wi-Fi**, **BT**, **Location** and **Hotspot**, and this PC's **Speaker** (**Phone as speaker**), **Video** (**Play on phone**), **Phone sound** (**Phone sound on this PC**) and **Mic** (**Phone as microphone**). A toggle that's on is lit. When the card is too narrow for them all in one row, they fold evenly onto a second row.

- A phone setting the phone doesn't allow shows a lock. Click it to see why.
- **Video** stays dimmed until a video plays on this PC. Hover over it to see why.
- **Mic** starts and stops the phone's microphone, the same as **Phone as microphone** in **Settings › Sound and media**. Tap **Start** on the phone when it asks. One phone at a time: starting it here stops another phone's. When another phone starts its microphone by itself, the one in use stays, and a notification offers **Switch**. When this phone can't, **Mic** is dimmed, with why under the toggles. If you had already arranged Home, add it with **Choose what it shows…**.
- Hover over **Speaker**, **Video**, **Phone sound** or **Mic** while it's on to see what it's doing, such as "Watching on Pixel". When the phone needs you to tap a notification or allow something, it says so under the toggles.
- **Phone sound** shows while the phone can send its sound. While it plays, a **Phone sound volume** slider shows under the toggles.
- **Small** shows only the toggles, all of them. **Medium** adds the **Phone sound volume** slider. **Large** adds **Ring**, **Vibrate** and **Silent**, the volumes (media, ring, notification and alarm), **Brightness** and **Automatic brightness**. What the phone can't change is greyed, with why under it.
- **Sound and display** at the top of the card opens those at any size, and **Less** closes them again. It doesn't change the card's size.
- `Tab` moves between the toggles and `Space` or `Enter` turns one on or off. Screen readers hear each one's full name, whether it's on, and why it can't be used.

## Customizing

Click the pencil (**Customize Home**) at the top of Home, press `Ctrl+E`, or run **Customize Home** from the Command Palette. A bar replaces the top of the page with **Undo**, **Redo**, **Reset**, **Add cards** and **Done**. Each card shows its size choices and **Hide**. The cards stay as they are but don't react to clicks while you arrange them.

- **Move a card:** drag it from anywhere on the card. The other cards make room, and a soft outline shows where it will land. Let go and it settles there. `Esc` while you're still holding it puts it back. Near the top or bottom of the window, Home scrolls.
- **Resize a card:** drag its left or right edge to make it wider or narrower, a column at a time. Drag its bottom edge to step through its sizes. The corner does both. A small label says what you'll get, such as **Large · 7 columns**.

Changes are saved as you make them, and each drag is one step for **Undo**. **Done** (or `Esc`) ends customizing, and the message that follows offers **Undo** for everything you changed in that session. **Reset** puts the default layout back, again with **Undo**.

**Add cards** lists the cards that aren't on Home, with what each does and its sizes. **Add** puts one where Home is shortest, scrolls to it and highlights it. A card you hid comes back with the size, width and choices it had. The same list shows the cards that are on Home with **Hide**, so you can tidy up Home from there without moving anything.

## Keyboard

While customizing:

| Keys | What they do |
| :--- | :--- |
| `Tab`, `Shift+Tab` | Card to card, in reading order. |
| Arrow keys (or `Alt` + arrow keys) | Move the card: Left and Right one column, Up and Down past the card above or below it. |
| `Shift` + Left, Right | Narrower, wider. |
| `Shift` + Up, Down, or `[` and `]` (or `-` and `+`) | Smaller, larger. |
| `Space` or `Enter` | Pick up the card. Then the arrow keys move it and `Shift` with the arrow keys resizes it, `Space` drops it (one step for **Undo**) and `Esc` puts it back. Each move is announced to screen readers. |
| `Delete` | Hide the card, with **Undo**. |
| `Ctrl+Z`, `Ctrl+Shift+Z` (or `Ctrl+Y`) | Undo, redo. |
| `Ctrl+E` or `Esc` | Done. |

Screen readers hear each card as a group with its place, for example "Notifications, columns 1 to 7, 3 of 8, medium".

## How cards line up

Home is 12 columns wide. Each card starts at a column and spans as many as you like, and sits right under the card above it in those columns, with the same gap everywhere. So there are no holes: when a card is hidden, or Now playing steps aside, the cards under it move up. When no card uses the columns on one side, the others take their width; **Customize** shows all 12 again, so you can put a card back there.

The columns get narrower with the window, but a card never gets narrower than 240 pixels: in a small window it takes more columns, and the cards beside it move under it if they no longer fit. Under about 616 pixels, Home is one column with every card full width. Nothing you set is lost: with room again, every card goes back to the columns you gave it. `Tab` and screen readers go through the cards top to bottom, then left to right.

Layouts saved before cards could be placed freely open just as they looked. A layout saved before **Call**, **Webcam** and **Transfers** were cards gets them at the top, where they showed before, and everything else stays where you put it.

## Reset every phone

**Settings › Appearance › Home layout › Reset Home on all devices** puts every phone's Home back to the default. Its **Undo** button brings the layouts back until you leave Settings.

## Good to know

- With nothing on Home but the phone card, Home says so and offers **Add cards** and **Reset**.
- Dropping files onto Home sends them to the phone, except while you're customizing.
- Another PC's Home (a paired PC) can't be customized yet.
