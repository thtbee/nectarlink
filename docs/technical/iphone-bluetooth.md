# An iPhone's notifications over Bluetooth

How "iPhone over Bluetooth (Preview)" is built, what its tests prove without an iPhone, and what
the first real one has to show. What goes over the air and the rules are in
[the protocol](../protocol/bluetooth.md#an-iphones-notifications); how to use it is in
[the guide](../guide/notifications.md#an-iphones-notifications).

## The parts

| Part | What it does |
|---|---|
| `desktop/iphone-bt` | No system code. Reads and writes the bytes of Apple's notification and media services and the battery service (`ancs`, `ams`, `battery`), turns one connection into events (`session`), keeps one iPhone connected (`runner`), writes a real one's bytes down and plays them again (`record`), and has a pretend iPhone (`fake`, for tests) |
| `desktop/iphone-radio` | The system's Bluetooth behind one trait (`Radio`, `Link`): Windows through `Windows.Devices.Bluetooth`, Linux through BlueZ on D-Bus. Finds and pairs iPhones |
| `desktop/iphone-texts` | No system code. OBEX (`obex`), texts (`map`, `message`), contacts and calls (`pbap`, `vcard`), the conversations at hand (`store`), what keeps them there (`runner`), and a pretend iPhone (`fake`) |
| `desktop/iphone-radio/src/texts.rs` | Links to those services: Windows through Winsock, and `RfcommServiceProvider` for what the iPhone connects to; Linux through BlueZ's profiles |
| `core/nectarlink-core/src/iphone_texts.rs`, `desktop/app/src/iphone_texts/` | An iPhone's texts, calls and contacts answer the questions any phone's do, so Messages and Calls know no difference |
| `desktop/iphone-radio/src/calls.rs`, `desktop/app/src/iphone_calls/` | Calls through this PC on Linux: BlueZ connects the iPhone as a phone, PipeWire has the sound and says over D-Bus which calls there are |
| `core/nectarlink-core/src/iphone_bridge.rs` | Takes what the app hands in and emits the events any phone's do; routes clearing, buttons, calls and music back; tells the iPhone how the bridge stands |
| `desktop/app/src/iphone_bridge/` | One bridge for each iPhone that is set up, the setup, and the conversions |
| `tools/iphone-test` | A small Windows program for someone with an iPhone: lists what comes, counts how often the connection went, and saves two files when it's told to |

`Session` and `Runner` read no clock and touch no radio, so the tests run a day in a moment, on a
clock of their own.

## Rules that aren't obvious

- **One thing at a time.** The iPhone answers a question in pieces on another channel, so nothing
  else is asked until the answer is whole or 5 seconds went by. What the user pressed goes first.
- **The first list is one event.** Everything marked as there before is read and handed over
  together, once it has been quiet for 1.5 seconds. With nothing at all, after 10 seconds: an empty
  list takes everything away here.
- **A listening that says nothing is made again** after 5, 30, 60, 120 and then every 600 seconds,
  until something comes. One made before **Share System Notifications** was on stays silent for good.
- **Clear is learned.** The second button is Clear on nearly every notification, in the iPhone's own
  language. "Clear" and "Dismiss" count at once, any other word once two apps use it. Until then the
  notification is cleared on the PC only, so nothing is declined or deleted by accident.
- **Windows shares the services** (`SharedReadAndWrite`), and this app never advertises that it wants
  an iPhone's notifications there: Windows keeps that for itself. Linux does advertise it, which is
  how an iPhone comes back by itself.
- **On Linux `Device1.Connect` isn't used**: it can connect the iPhone the classic way and move its
  sound to the PC. `Bearer.LE1` is, where BlueZ has it.
- **After more than 20 seconds between two turns** the PC slept: the link is dropped and made anew.
- **A text pops up once.** Its notification does that. The texts themselves only fill Messages; a
  notification from the iPhone's Messages app is also the sign to look for a new one.
- **Texts read here stay read here**, whatever the iPhone does with what it's told.
- **Nothing waits for Bluetooth but its own threads.** Texts and calls are turned on by a click and
  started from async code, and on Linux a D-Bus call that waits there ends the app.
- A Mac has none of this. There the system itself shows an iPhone's notifications.

## What the tests prove

- Answers cut at every byte, in one-byte pieces, repeated, out of order, never coming, or about
  something else (`desktop/iphone-bt/src/tests.rs`).
- Ten times away and back shows nothing twice, also with an iPhone that forgets to say what is old.
- On Linux the same through a pretend BlueZ on a private D-Bus, both ways, with pairing
  (`desktop/iphone-radio/src/linux/tests.rs`).
- From the pretend iPhone into the app's own list, calls and player (`desktop/app/src/iphone_bridge/tests.rs`).

- Texts, contacts and calls: every format against bytes written out by hand, long ones in small
  pieces, an iPhone that refuses, leaves and comes back, and the way through a pretend BlueZ.

- Bluetooth that goes in the middle: an iPhone that leaves inside an answer, or stays and says
  nothing, and texts that are turned off while they're opened or while something is asked for.
  Whoever asked always hears an end. All of it is started from async code there, as the app does.

## What they don't prove

- **Windows: hardly anything with real Bluetooth.** CI's machine is a Windows Server without any (no
  device, its services stopped). What ran there: asking for the adapter ("missing"), listing paired
  phones (none), and refusing an address that isn't paired. The program that waits for iPhones'
  news asked Windows for its service and was refused. Links, notifications, music, texts, contacts
  and calls are compiled and no more.
- **Linux: the D-Bus side only.** BlueZ and PipeWire are pretend ones, so how the real ones behave
  is open.
- **No real iPhone** has been near any of it.

## What the first real iPhone has to show

Nothing below is proven yet. The first column is what we expect; the last says where to look when it
isn't so. `iphone-test.exe` answers most of it, and its `raw` file becomes a test with
`record::replay`.

| # | Has to happen | If not |
|---|---|---|
| 1 | Windows: pairing the classic way also makes the low energy pairing. Within 12 seconds of pairing from our page the bridge connects, without a second number | `windows.rs`, `pair`: the second pairing is asked for then. Else pair in Windows' settings |
| 2 | The iPhone shows **Share System Notifications** next to the PC, and notifications come once it's on | The PC may have to be listed as another kind of device; the words on the page |
| 3 | A notification arrives within 3 seconds, words included, with the iPhone locked and Show Previews at Always | `session.rs`: the time between event and question |
| 4 | What was there before comes marked as such, and nothing pops up again after a return | The rule for unmarked old ones in `Session::whole` |
| 5 | The date is in the iPhone's own time, seconds last | `clock::parse_date` |
| 6 | The second button says Clear in the iPhone's language, and clearing works both ways | `Memory::means_clear` |
| 7 | A call comes as category 1 with the caller's name as its title; Answer and Decline work | `Session::call_seen` |
| 8 | An answered call comes as category 12, which Apple's list doesn't have, with an End button | Then a call here ends when it's answered. That's honest, but shorter |
| 9 | What plays comes with title, artist, length and position, and both volume buttons work | `ams.rs` |
| 10 | The battery level comes without any permission | `Service::Battery` |
| 11 | It stays connected for 8 hours and a night in the same room, and is back within a minute of a return, untouched | `REACH_AGAIN` and `REOPEN_AFTER` in `runner.rs` |
| 12 | It's back after the PC slept, and after Bluetooth was off and on, on either side | `SLEPT` in `runner.rs`; the tray's resume event |
| 13 | With Phone Link open but not set up, and with it set up for this iPhone, notifications still come here | The page's words; whether turning our listening off also turns Phone Link's off |
| 14 | "Connected but shows no notifications" is right for a pairing from before, and forgetting on both sides helps | The page's words |
| 15 | Linux: the iPhone connects by itself to a PC that advertises, on Ubuntu and Fedora, with and without `Bearer.LE1` | `linux.rs`, `Solicits`: it may also have to look like another kind of device |
| 16 | Linux: a new pairing doesn't break an older one of the same iPhone, and its sound stays where it was | `linux.rs`, `reach` |
| 17 | An iPad does the same, and is found although it says it's a computer | `is_phone_class` |
| 18 | A second Bluetooth adapter of another make behaves alike | |
| 19 | Texts: **Test texts** in `iphone-test.exe` says yes for texts, contacts and calls, on a PC where Phone Link was never set up and on one where it was | `map.rs`, `pbap.rs`; the names of the iPhone's switches on the page |
| 20 | Which switches the iPhone shows for a PC, word for word, and whether it asks anything | The words on the page |
| 21 | How many texts it lists right after connecting, whether from before too, and whether it lists sent ones | The words "recent texts"; `FIRST` in `runner.rs` |
| 22 | A new text shows in Messages within 5 seconds, without its notification as a help | `Doors::open`: whether Windows and BlueZ take our service, and the iPhone connects to it |
| 23 | An answer arrives, and shows once on both sides | `Store::settle` |
| 24 | Reading here marks the text as read there | Nothing is promised |
| 25 | Asking for texts moves no sound to the PC and ends no call | `windows/texts.rs`, `linux/texts.rs` |
| 26 | Linux: it works next to the system's own OBEX service (`obexd`) | `register` in `linux/texts.rs` |
| 27 | Linux: with **Calls through this PC** on, the iPhone connects as to a car within a minute, on Ubuntu and Fedora with PipeWire 1.4 or later | `connect` in `linux/calls.rs`; whether WirePlumber lets this PC be a hands-free set |
| 28 | A call rings here once, with the caller's name; answering here brings the sound here, both ways | `has_line` in `desktop/app/src/iphone_calls/mod.rs` |
| 29 | Dialing here calls without a tap on the iPhone. Hang up, hold and the keypad work, and Mute silences this PC's microphone alone | `linux/calls.rs` |
| 30 | A second call while one goes on: answering holds the first | `HoldAndAnswer` |
| 31 | Turning the switch off gives calls and sound back to the iPhone at once | `let_go` in `linux/calls.rs`; whether PipeWire takes it back by itself |
