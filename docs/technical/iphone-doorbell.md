# Waking an iPhone over Bluetooth

How the doorbell is built on the PC and on the iPhone, what the tests prove without an iPhone, and what
the first real one has to show. What goes over the air is in [the protocol](../protocol/doorbell.md).

## The parts

| Part | What it does |
|---|---|
| `core/nectarlink-core/src/doorbell.rs` | Makes and checks rings and hellos, keeps the keys, and says when a ring is worth it |
| `desktop/iphone-radio/src/doorbell.rs` | The service behind one trait (`Bell`): Windows through `GattServiceProvider`, Linux through BlueZ's GATT and advertising managers |
| `desktop/app/cpp/mac_doorbell.mm`, `desktop/app/src/mac/doorbell.rs` | The same on macOS, through `CBPeripheralManager` |
| `desktop/app/src/doorbell/` | Runs the service while an iPhone needs it, knows which iPhone is there, and wakes one for the user, for Find phone and for an unlock |
| `core/nectarlink-core/src/node/visit.rs` | The short visit that follows a ring, on both sides |
| `ios/App/App/Doorbell/` | The iPhone's side: setting it up, which rings count, the visit, and what the user is told |
| `ios/App/Platform/AccessoryRadio.swift` | Its Bluetooth: iOS's list of accessories (AccessorySetupKit) and the connection (Core Bluetooth) |
| `ios/App/App/NodeLifecycle.swift` | Starts the core asleep when iOS started the app for a ring, and ends a visit when the app is opened |

## Rules that aren't obvious

- **The service runs only while it's needed**: from the moment an iPhone asks to be set up, and as
  long as one is. Nothing is advertised before.
- **A hello means someone listens.** The iPhone subscribes first and writes its hello after that, on
  every connection. The PC rings nobody that didn't.
- **Nothing waits for Bluetooth but its own threads.** The core rings from async code, and on Linux
  a D-Bus call that waits there ends the app. A ring goes out on a thread of its own; while the
  system still holds one, no other follows.
- **Every 20 seconds** the PC checks that Bluetooth still has the service, and makes a new one after
  Bluetooth was off or BlueZ was restarted. It checks at once when the PC wakes up.
- **Windows and macOS ask the user themselves** when an iPhone wants to pair. On Linux NectarLink
  asks, and only during those three minutes: not every desktop has something that would. It lets the
  iPhone pair and nothing else come with it.
- **On Linux a ring reaches every iPhone that's connected to the service.** BlueZ has no way to
  notify one of them. The others drop it: it isn't made with their key.
- **On macOS anyone near can find the service** for as long as it runs. macOS has one way of
  advertising. Finding it gives nothing: a hello needs the key.
- **At the doorbell an iPhone proves which one it is**, so the page for its notifications doesn't ask
  which Bluetooth device it is.
- **The iPhone's app keeps the key and the counters**, not its core: iOS may start the app before
  there's a core. The key is in the Keychain, readable after the first unlock. A counter is saved
  before anything is done with it.
- **The PC is chosen in iOS's own list.** Since iOS 26 that's the only kind of accessory for which iOS
  starts an app again that it had stopped (Apple's TN3115). It does so for a connection or a notification
  the app waits for, so the app always has one or the other open.
- **iOS wakes the app for nobody** after its user swiped it away, after Bluetooth was turned off in
  Settings, and before the first unlock after a restart. The page in the app says so for the first two.
- **A visit is no session.** The core stays asleep for it, and the PC shows the iPhone asleep.

## What the tests prove

- Rings and hellos changed in any byte, cut short, repeated or made with another key are refused.
- Two devices over localhost: setup, a second setup while the first still works, rings for what
  waits, waking, ending it on either side while the other is away, a restart, and unpairing
  (`core/nectarlink-core/tests/two_devices/doorbell.rs`).
- On Linux the whole service against a pretend BlueZ on a private D-Bus, also an old one and an
  adapter with little room (`desktop/iphone-radio/src/linux/doorbell/tests.rs`).
- The service's coming and going with a pretend Bluetooth (`desktop/app/src/doorbell/tests.rs`):
  missing, off, gone in the middle of a ring or while an iPhone pairs, and a ring that never comes
  back. Rings are asked for from async code there, as the core does it: a system call that waits
  would end the app.
- BlueZ that stops while an iPhone is there.
- Two devices over localhost: a visit takes what's small and leaves the rest, everything arrives
  once when the app is opened in the middle of it, and nobody without a doorbell gets in
  (`core/nectarlink-core/tests/two_devices/visit.rs`).
- The iPhone's logic with a pretend Bluetooth: setup and every way it fails, repeated and foreign
  rings, a locked Keychain, a restart, and what's told how often (`ios/Tests/doorbell/`).

## What they don't prove

- **Windows: nothing of the service has run yet.** CI's machine is a Windows Server without any
  Bluetooth (no device, its services stopped), so `serve` ends at its first question, "is there an
  adapter?", with "missing". Making the service, advertising, hellos, rings, and what Windows does
  when Bluetooth goes off meanwhile are compiled and no more. A Windows PC with Bluetooth shows the
  start and the end of it without an iPhone:
  `cargo test -p nectarlink-iphone-radio -- --nocapture windows::`.
- **macOS: the same.** The Objective-C is compiled and linked. The tests only turn its numbers into
  reasons and never start the service.
- **The iPhone's Bluetooth** (`AccessoryRadio.swift`): no test runs it, as a simulator has none.
- **No real iPhone** has been near any of it.

## What the first real iPhone has to show

Nothing below is proven yet.

| # | Has to happen | If not |
|---|---|---|
| 1 | The iPhone finds the PC in its picker within seconds of tapping, on Windows, Linux and macOS | Whether it needs the service data or a name in the advertisement (`SERVICE_DATA`) |
| 2 | Windows asks to pair by itself, where the user sees it, and the iPhone's hello comes after a yes | The protection level in `windows/doorbell.rs` |
| 3 | An iPhone that's already paired with the PC for its notifications isn't asked again, and the other way round | Whether both get by with one pairing |
| 4 | With the app closed by iOS (not swiped away) a ring starts it, and what waited arrives within 10 seconds | The numbers in `Pace`; whether iOS gives the app less time |
| 5 | It works after an hour, after a night, and after the iPhone left the room and came back | Whether the iPhone connects to a PC that can't be found any more (`show(false)`) |
| 6 | It works again after the PC slept, after Bluetooth was off and on, on either side, and after a restart of each | `tend` in `desktop/app/src/doorbell/mod.rs` |
| 7 | Two PCs and two iPhones: each ring wakes the right one | `here` in the same file |
| 8 | Find phone on a closed app shows its notification with a sound | The iPhone's side |
| 9 | An unlock at the lock screen brings the iPhone's notification while the lock screen still waits | `WAKE_WITHIN` |
| 10 | Notifications over Bluetooth and the doorbell run side by side for a day | Whether Windows shares the connection |
| 11 | The iPhone's battery after a day with it on, against a day with it off | The waits in `RING_AGAIN` |
| 12 | Linux: pairing from the iPhone shows our question on GNOME and KDE, and the desktop's own one doesn't come up as well | `agent` in `linux/doorbell.rs` |
| 13 | iOS keeps the PC in its list under Settings, and removing it there ends the doorbell on both sides | `accessoryRemoved` in `AccessoryRadio.swift` |
| 14 | No question about Bluetooth comes besides iOS's own list | When `CBCentralManager` is made (`connect`) |
| 15 | After an update of the app from the App Store the doorbell still wakes it | `willRestoreState` |
| 16 | What turning Bluetooth off in Control Center does to it, against turning it off in Settings | What the page in the app says about it |
