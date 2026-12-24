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
- A Mac has none of this. There the system itself shows an iPhone's notifications.

## What the tests prove

- Answers cut at every byte, in one-byte pieces, repeated, out of order, never coming, or about
  something else (`desktop/iphone-bt/src/tests.rs`).
- Ten times away and back shows nothing twice, also with an iPhone that forgets to say what is old.
- On Linux the same through a pretend BlueZ on a private D-Bus, both ways, with pairing
  (`desktop/iphone-radio/src/linux/tests.rs`).
- From the pretend iPhone into the app's own list, calls and player (`desktop/app/src/iphone_bridge/tests.rs`).

The Windows calls themselves are compiled, and run as far as a PC without an iPhone lets them:
reading the radio, listing paired phones, and refusing an unknown one.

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
