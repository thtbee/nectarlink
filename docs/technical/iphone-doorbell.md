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
  system still holds one, no other follows. When it turns out not to have gone out, the core hears it
  (`doorbell_missed`), and nobody waits 25 seconds for an iPhone that's out of range. Linux and macOS
  don't say that about a single ring; there it's only known when the iPhone's connection ends.
- **Every 20 seconds** the PC checks that Bluetooth still has the service, and makes a new one after
  Bluetooth was off or BlueZ was restarted. It checks at once when the PC wakes up.
- **Windows and macOS ask the user themselves** when an iPhone wants to pair. On Linux NectarLink
  asks, and only during those three minutes: not every desktop has something that would. The question
  brings the window up from the tray, and goes when BlueZ stops asking. It lets the
  iPhone pair and nothing else come with it. A device that shows no number is refused without a
  question: the user expects one about their iPhone and would say yes. Devices that were paired
  before go on as always.
- **The app says when the core may ring** (`doorbell_ready`): a ring asked for before the app noted
  which iPhone said hello would be lost.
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

## What a stranger in range can do

- **Without pairing:** connect, and no more. Rings and hellos need an encrypted link.
- **Look like the PC:** advertise the same service and take the iPhone's hello. It can't make the
  ring that has to follow, so the iPhone doesn't count the setup as done.
- **Make the system ask about pairing.** Connecting is enough for that: the other device starts a
  pairing, and needs nothing of the service for it. Android has a public call that does it
  ([`createBond`](https://developer.android.com/reference/android/bluetooth/BluetoothDevice#createBond())).
  Touching the service brings it up too: Apple's
  [guide](https://developer.apple.com/library/archive/documentation/NetworkingInternetWeb/Conceptual/CoreBluetooth_concepts/BestPracticesForSettingUpYourIOSDeviceAsAPeripheral/BestPracticesForSettingUpYourIOSDeviceAsAPeripheral.html)
  says that a protected value starts pairing. So hiding the protected parts would only help against
  a device that touches them by accident.
  - On Linux NectarLink answers only during the three minutes of a setup; at any other time the
    desktop's own agent decides.
  - On Windows and macOS the system asks, and the app has no say in it. The call that would hand such
    questions to an app on Windows
    ([`TryRegisterForAllInboundPairingRequests`](https://learn.microsoft.com/en-us/uwp/api/windows.devices.enumeration.deviceinformationpairing.tryregisterforallinboundpairingrequests))
    "only works with Windows 10 IoT Core". Neither system tells the app that a pairing was refused, so
    it can't pause after one. If it could, a stranger could switch the doorbell off that way.
  - Whether the question comes again and again isn't written down in the pages of
    [Microsoft](https://learn.microsoft.com/en-us/windows/uwp/devices-sensors/gatt-server) or Apple.
    It has to be tried (13).

## What the tests prove

- Rings and hellos changed in any byte, cut short, repeated or made with another key are refused.
- Two devices over localhost: setup, a second setup while the first still works, rings for what
  waits, waking, ending it on either side while the other is away, a restart, and unpairing
  (`core/nectarlink-core/tests/two_devices/doorbell.rs`).
- On Linux the whole service against a pretend BlueZ on a private D-Bus, also an old one and an
  adapter with little room (`desktop/iphone-radio/src/linux/doorbell/tests.rs`).
- The service's coming and going with a pretend Bluetooth (`desktop/app/src/doorbell/tests.rs`):
  missing, off, gone in the middle of a ring or while an iPhone pairs, and a ring that comes back
  when another service runs already. Rings are asked for from async code there, as the core does it: a system call that waits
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
| 13 | Windows and macOS: an unpaired device that asks to pair over and over brings up few questions, and none after a no. [How to try it](#trying-check-13), without an iPhone | Not being connectable while every iPhone with a doorbell is connected, on the condition below |
| 14 | Linux: BlueZ asks with a number for a real iPhone, also on an adapter from before Bluetooth 4.2 | `request_authorization` in `linux/doorbell.rs` refuses a device without one |
| 15 | Linux: the iPhone comes back by itself although the service's ID isn't in the advertisement any more | `service_uuids` in `linux/doorbell.rs`; then the ID has to stay, and the protocol page has to say so |
| 16 | iOS keeps the PC in its list under Settings, and removing it there ends the doorbell on both sides, also when the app wasn't running then | `accessoryRemoved` in `AccessoryRadio.swift` |
| 17 | No question about Bluetooth comes besides iOS's own list | When `CBCentralManager` is made (`connect`), and `NSBluetoothAlwaysUsageDescription` in `ios/project.yml` |
| 18 | After an update of the app from the App Store the doorbell still wakes it | `willRestoreState` |
| 19 | What turning Bluetooth off in Control Center does to it, against turning it off in Settings | What the page in the app says about it |
| 20 | After a restart, unlocked once and the app not opened, a ring wakes it | `Stage` in `NectarLinkApp.swift`, which builds the app after the first unlock |
| 21 | iOS asks before an app takes a PC out of its list (developers report that since iOS 26). A no leaves the PC there, wakes nothing, and iOS's own list shows the PC again at the next setup | `removeLeftOvers` in `AccessoryRadio.swift` |
| 22 | Windows: a paired iPhone that walks away without a word is noticed, and "Wake" says at once that it isn't near | What `NotifyValueForSubscribedClientAsync` answers in `windows/doorbell.rs`; `SessionStatusChanged` beside it |
| 23 | macOS takes the service with a protected characteristic that's only notified | `mac_doorbell.mm`, the permissions of the ring |

### Trying check 13

It needs no iPhone: a Windows PC or a Mac with Bluetooth, where the service runs, and any Android
phone that was never paired with it, with an app that shows Bluetooth LE devices and can pair with
them. The app runs the service only once an iPhone asked to be set up, so without one something else
has to start it. There's nothing for that yet.

1. Connect to the PC and do nothing else. Does the system ask anything?
2. Ask to pair ten times in a row, without touching the service, and leave the question unanswered.
   How many come up, one after another or on top of each other, and also on the lock screen?
3. Say no, and ask again ten times. Does it stop after the no, and for how long?
4. The same by subscribing to the ring instead of asking to pair.

If it doesn't stop, the best way out is not to be connectable while every iPhone with a doorbell is
connected. They lose nothing by that, and nobody else can connect meanwhile. While one of them is
away the PC has to be connectable again, so it's a limit and no cure.

It hangs on one condition: **the PC must surely notice when an iPhone leaves.** If it misses that, the
iPhone can't come back, and its rings are lost. Apple's pages name only an unsubscription as what an
app hears, not a connection that broke. On Windows check 22 has to show it. There it also has to be
tried whether a connected device still gets rings once the advertising stopped: Microsoft's pages
don't say, and developers report both.
