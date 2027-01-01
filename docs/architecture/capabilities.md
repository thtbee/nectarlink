# Capability matrix

The capability matrix decides, for every feature and every paired device,
whether the feature is **Available**, **Partial**, **Locked** or
**Unsupported**, and what the user can do about it. Both apps render their UI
from the matrix, computed by `nectarlink-core` (`features/`), so the phone
and PC agree about what works.

## Inputs

| Input | Source |
|---|---|
| Capabilities of both devices | Each device's `hello.caps` / `hello.update` (protocol §6, registry in `docs/protocol/capabilities.md`); the peer's are stored, so the matrix also works while it is offline |
| Phone power level | The phone's `hello.power` |
| OS versions | `DeviceInfo.os_ver`: Android release (`"16"`), Windows build (`"10.0.26200"`) |
| Enabled connection paths | LAN always; relay when Away mode is on |
| Per-device toggles | The user's switches for this paired device (`DEVICE_TOGGLES`) |
| Feature registry | Static definitions compiled into the core (`FEATURES`) |

The matrix is recomputed whenever an input changes and emitted as
`NodeEvent::Capabilities` only when it actually changed. `Node::capabilities`
returns it on demand.

## Feature definitions

Each feature is declared once, in Rust. Requirements name the **phone** and
the **desktop**, never "local" and "peer": the same definitions evaluated on
either device give the same answer.

```rust
pub struct FeatureDef {
    pub id: &'static str,              // e.g. "clipboard.auto_phone_to_pc"
    pub group: FeatureGroup,           // Notifications, Clipboard, Files, Mirroring…
    /// Every requirement must hold for the feature to be Available.
    pub requires: &'static [Requirement],
    /// If `requires` fails, this weaker set may still give a Partial state.
    pub partial: Option<PartialDef>,
}

pub enum Requirement {
    /// The device in `role` (Phone or Desktop) announces capability `id`.
    /// `unlock` says how a missing capability is obtained.
    Cap { role: Role, id: &'static str, unlock: Unlock },
    PowerAtLeast(PowerLevel),          // phone: Basic < Assist < Elevated
    AndroidAtLeast(u32),               // phone's Android release
    WindowsBuildAtLeast(u32),          // desktop's Windows build
    Path(ConnectionPath),              // e.g. Relay (Away mode)
    DeviceToggle(&'static str),        // per-device user permission
    PhoneAllows(&'static str),         // the phone's own switch of that name for the desktop
}

pub enum Unlock {
    Power(PowerLevel),                 // the phone offers it from this level on
    Permission(Permission),            // … once this Android permission is granted
    Addon(&'static str),               // the desktop offers it once the add-on is installed
    UpdateApp,                         // every current app offers it: that app is too old
}

pub struct PartialDef {
    pub requires: &'static [Requirement],
    pub limit: &'static str,           // translation key, e.g. "clipboard.limit.manual"
}
```

## States

```rust
pub enum FeatureState {
    Available,
    /// Works, with a limitation shown inline, plus how to remove it (if possible).
    Partial { limit: &'static str, upgrade: Option<Upgrade> },
    /// Doesn't work yet, but the user can unlock it.
    Locked { upgrade: Upgrade },
    /// Can't work on this device pair; explained, not actionable.
    Unsupported { reason: UnsupportedReason },
}

pub struct Upgrade { pub action: UpgradeAction, pub effort: Effort }   // Effort: Instant | Minutes(n)

pub enum UpgradeAction {
    RaisePower(PowerLevel),            // open "Choose your power" at that level   (Assist ~1 min, Elevated ~2 min)
    GrantPermission(Permission),       // e.g. notification access                 (instant)
    EnableAddon(&'static str),         // e.g. install the virtual camera          (~1 min)
    EnablePath(ConnectionPath),        // e.g. turn on Away mode                   (instant)
    EnableDeviceToggle(&'static str),  // flip a per-device permission             (instant)
    AllowOnPhone(&'static str),        // the phone has to allow it for this PC    (instant)
    UpdateApp(Role),                   // that device's app is too old             (~2 min)
    SetUpBluetooth,                    // the PC gets it from the iPhone over Bluetooth (~5 min)
}

pub enum UnsupportedReason {
    DeviceKinds,                       // the pair isn't one phone + one desktop
    AndroidTooOld { needs: u32 },
    WindowsTooOld { needs_build: u32 },
    NotOnThisDevice,                   // right power level, still not offered (hardware/OEM)
    HarmonyOs,                         // Assist needed, and the phone says its system won't run it
    Headless,                          // the PC is a server without a screen (#731)
    NotOnIphone,                       // iOS lets no app do it
    NotYetOnIphone,                    // the iPhone app doesn't do it yet, and there's no newer one
}
```

### How each requirement is checked

- `Cap`: met if announced. Otherwise, by `unlock`: `Power(level)` gives
  `RaisePower(level)` if the phone is below that level, and
  `NotOnThisDevice` if it already has it; the others give the matching
  upgrade. `Power(Assist)` on a phone that announces
  `input.assist_blocked` (HarmonyOS 5 and later, #541) is impossible:
  `HarmonyOs`.
- `Cap`, `Peer`, `Here` on a server (`DeviceKind::Server`, #731): what it
  doesn't announce is impossible, `Headless`. Nothing installs or turns it
  on there, so the apps hide it instead of offering an update or an add-on.
- `AndroidAtLeast` / `WindowsBuildAtLeast`: an older OS can't be fixed, so the
  requirement is impossible. An unparseable version doesn't block anything.
- `Path`, `DeviceToggle`, `PowerAtLeast`: give the matching upgrade.
- `PhoneAllows(t)`: on the phone, the same as `DeviceToggle(t)`. On the
  desktop, met if the phone's last `hello.update.allows` lists `t`, or while
  the phone never sent `allows` (an app before 0.1.7); otherwise
  `AllowOnPhone(t)`. Features list it before the matching `DeviceToggle`,
  so while the phone hasn't allowed it the PC's switch shows as waiting on
  the phone, whether it's on or off. `files.browse_phone` has no `DeviceToggle`:
  the PC's `storage` switch is about the mount. Used by `files.storage`,
  `files.browse_phone` (`storage`), `media.phone_mic` (`mic`),
  `device.unlock` and `device.unlock_from_phone` (`unlock`),
  `device.wifi_share` (`wifi_share`), the clipboard
  features (`clipboard`, and `clipboard_receive` for `clipboard.pc_to_phone`)
  and `device.links_to_phone` (`links`).

### How a state is chosen

1. All `requires` hold: **Available**.
2. Else, if a `partial` set holds: **Partial**. Part of the feature works, so
   this wins even when the rest never will; `upgrade` is the easiest unmet
   requirement of the full set, or none if one of them is impossible.
3. Else, if any requirement is impossible: **Unsupported**, with the first
   reason.
4. Else: **Locked**, with the lowest-effort upgrade among the unmet
   requirements (declaration order breaks ties). For a switch newer than some
   apps (`NEWER_THAN_SOME_APPS`), updating the phone's app comes before allowing it
   there: an older app has no such switch.

A pair that isn't one phone (or tablet) and one desktop (or laptop) has every
feature Unsupported (`DeviceKinds`). An `Unknown` device kind falls back to
the OS (`android`/`ios` → phone, `windows`/`macos`/`linux` → desktop).

A server (`nectarlink daemon`, #731) counts as a desktop. With a phone, only
the features in `HEADLESS_FEATURES` apply: `device.find_phone`,
`device.battery`, `device.links_to_phone`, `clipboard.pc_to_phone`,
`files.send`, and `clipboard.auto_phone_to_pc` when the server announces
`clip.write`. Every other phone and PC feature is Unsupported (`Headless`),
whatever is announced. Apps before 0.1.7 read `server` as `Unknown` and so
treat it as a PC, gated by what it announces.

Two phones (or a phone and a tablet) get the features
of `ANDROID_PAIR_FEATURES` instead, from this device's side: `pair.battery`
and `pair.ring` (the other device's battery, and ringing it),
`pair.notifications` (its notifications shown here: it offers
`notify.mirror` and this device `notify.show`, toggle `notifications`),
`pair.clipboard`, `pair.files` and `pair.links` (sending it the clipboard,
files and links), and `pair.control` (this device as the other one's
touchpad and keyboard: it offers `input.inject`, with Elevated there, and
lets this one in with its `remote_input` toggle), and `pair.screen` (the
other one's screen here: it offers `mirror.capture.phone` and this device
`mirror.view.phone`; its user answers each time). Their requirements name the other device (`Peer`) and
this one (`Here`) rather than a role. Every other pair has them
Unsupported, as two phones have the PC features. With an iPhone in the pair,
`pair.notifications` and `pair.control` never work towards it
(`NotOnIphone`), and it doesn't show another phone's notifications yet.

Two PCs get `DESKTOP_PAIR_FEATURES` the same way (#432): `pc.battery` and
`pc.ring` (the other PC's battery, and ringing it), `pc.clipboard`
(it offers `clip.write`, toggle `clipboard`), `pc.files` (it offers
`files.transfer`, toggle `files`), `pc.links` (it offers `link.open`;
its own `links` toggle for this PC is checked when a link arrives, #731) and
`pc.screen` (it offers `mirror.capture.pc` and this PC `mirror.view`; its
`pc_screen` toggle for this PC, or its user, decides when it's asked).
Every PC offers `clip.write`; what one
copies goes to the other while Sync clipboard is on, and a PC ignores
clipboard changes it made itself, so nothing bounces back.

## iPhone

An iPhone or iPad is `os = "ios"`, a phone or tablet with no power level
(`n/a`). iOS has no Assist, no Elevated and no notification access, and some
features come later, so the reasons that fit an Android phone would mislead.
Every feature in `FEATURES` is in exactly one of three groups
(`features/iphone.rs`, held to it by a test):

- **Never** (`IPHONE_NEVER`): iOS lets no app do it. `NotOnIphone`, whatever
  is announced.
- **Later** (`IPHONE_LATER`): the app doesn't do it yet. `NotYetOnIphone`,
  unless the phone announces one of the capabilities listed with the feature;
  then it's worked out like any other, so a PC older than the iPhone app
  doesn't hold it back.
- **Works**: worked out like any other.

Four of the second group don't wait for the app: `notifications.mirror`,
`calls.alerts`, `calls.control` and `media.phone_control` come over Bluetooth
with no app open ([the bridge](../protocol/bluetooth.md#an-iphones-notifications)).
With a PC that offers `bridge.ios` they are `Locked` with `SetUpBluetooth`
until the bridge to **this** iPhone works, then `Partial` with a limit that says
what Bluetooth doesn't give. Only the PC's own switch for the phone counts
besides that. Both devices know how it stands (`bridge.state`), so both work
out the same.

Where a requirement is checked for an iPhone, `Power`, `PowerAtLeast`,
`AndroidAtLeast` and the permissions iOS doesn't have (notification access, Do
Not Disturb, system settings, SMS, phone, storage) are impossible instead of
something to unlock, and a feature of the second group never asks for an
update. Photos and contacts it hasn't allowed are asked for like on any phone. An
iPhone without `unlock.key` has no Face ID or Touch ID: `NotOnThisDevice`. `clipboard.auto_phone_to_pc` falls back to its one-tap form by itself.
Adding a feature means sorting it for the iPhone too: the test fails until it
is in one of the groups.

## Phone permissions

`PERMISSION_CAPS` names, for each permission the features use, the
phone capabilities it unlocks. `phone_permissions(os, caps)` reads from what a
phone announces whether it has each one (any of its capabilities announced),
so a PC can list what a phone hasn't allowed (Settings › Power and permissions) without
a message of its own. For an iPhone it lists only the permissions iOS has: the
ones its app asks for (photos, contacts), and any other it has. A core test keeps the list in step with
`FEATURES`.

## Per-device toggles

`DEVICE_TOGGLES` (`core/nectarlink-core/src/features/mod.rs`) defines 30 per-device
policy toggles — 19 on by default (`notifications`, `messages`, `calls`,
`call_audio`, `contacts`, `clipboard`, `clipboard_receive`, `files`, `links`,
`media`, `photos`, `recordings`, `toggles`, `pc_actions`, `mirroring`,
`phone_screen`, `webcam`, `mic`, `wifi_share`) and 11 off by default (`storage`, `pc_mirror`, `pc_camera`, `pc_screen`,
`remote_input`, `commands`, `remote_files`, `pc_folders`, `unlock`, `backup`,
`contacts_backup`). Toggles are this device's
local policy settings for a peer (distinct from wire capabilities in
`hello.caps`, which declare what a device can technically provide) and are
stored locally in `peer_toggles` (with enabled switches shared via
`hello.update.allows` where `PhoneAllows` applies). A feature the PC user
switched off is Locked on the PC while the phone may still show it as
Available. Everything else in the matrix is identical on both devices.

## Examples (phone at Basic, all Basic permissions granted)

| Feature | Requires | Partial | State |
|---|---|---|---|
| `clipboard.pc_to_phone` | phone `clip.write`, toggle `clipboard` | None | Available |
| `clipboard.auto_phone_to_pc` | phone `clip.read.auto` (Elevated), toggle | phone `clip.share` → "Manual: tap to send" | Partial, upgrade → Elevated · ~2 min |
| `notifications.sensitive` | phone `notify.sensitive` (Elevated), toggle | None | Locked → Elevated · ~2 min |
| `mirroring.control` | phone `mirror.capture`, `mirror.input` (Assist) | None | Locked → Assist · ~1 min |
| `mirroring.app_windows` | phone `mirror.virtual_display` (Elevated), Elevated, Android ≥ 11 | None | Locked → Elevated |
| `mirroring.app_manage` | phone `mirror.apps.manage` (Elevated), toggle `mirroring` | None | Locked → Elevated |
| `mirroring.app_list_all` | phone `mirror.apps.all` (Elevated), toggle `mirroring` | None | Locked → Elevated |
| `mirroring.key_mapping` | phone `mirror.capture`, `mirror.touch.multi` (Elevated), desktop `mirror.view`, toggle `mirroring` | None | Locked → Elevated |
| `camera.webcam` | phone `camera.stream` (camera permission), desktop `camera.virtual`, desktop `addon.vcam`, Windows build ≥ 19041, toggle `webcam` | None | Locked → install virtual camera · ~1 min |
| `camera.webcam_screen` | phone `mirror.capture`, desktop `camera.screen`, `camera.virtual`, `mirror.view`, toggles `webcam` and `mirroring` | None | Available |
| `media.play_on_phone` | desktop `media.stream`, phone `media.watch`, toggle `media` | None | Available |
| `media.phone_mic` | phone `mic.stream`, desktop `mic.listen`, toggle `mic` | None | Available |

The full registry is `FEATURES` in `core/nectarlink-core/src/features/registry.rs`.

## UI contract

- Both UIs receive `CapabilityMatrix { device, features: Map<FeatureId, FeatureState> }`.
- **Available:** normal control.
- **Partial:** normal control plus an inline hint (`limit`) and, if present, an
  "Unlock" affordance.
- **Locked:** greyed control with a chip showing the level and effort (e.g.
  "Elevated · ~2 min"). Tapping it opens the setup sheet for `upgrade.action`,
  and on success returns to the feature.
- **Unsupported:** hidden in compact views, shown with the reason in settings.
  For an iPhone the PC app leaves such cards, tiles and pages out of Home and
  the rail, and says "iPhone doesn't allow this." or "Not on iPhone yet."
  where the feature has a page or a row of its own.
