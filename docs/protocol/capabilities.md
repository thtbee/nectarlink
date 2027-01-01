# Capability registry

Capability IDs a device may announce in `hello.caps` and `hello.update`
(protocol §5 to 6). A device announces a capability only when it can provide it
**right now**: with its current power level, permissions, add-ons and OS
version.

IDs are lowercase dotted strings (`[a-z0-9._-]`, at most 64 bytes). Receivers
ignore malformed IDs, IDs they don't know, and anything beyond 256 entries.
New IDs may be added in any release; an ID is never reused with a different
meaning.

The capability matrix (`docs/architecture/capabilities.md`) turns these into
feature states. "Unlocked by" is what the matrix offers the user when the
capability is missing. Wire capability IDs are distinct from local settings
(such as `localsend.enabled`) and per-device policy toggles (`DEVICE_TOGGLES`,
documented in `docs/architecture/capabilities.md`).

A server without a screen (`kind: "server"`, `nectarlink daemon`, 0.1.7)
announces only `core.ping`, `device.ring`, `files.transfer`, `update.hint`,
`diag.link`, `link.rest`, and `clip.write` when its config takes text. Nothing unlocks the
rest on a server.

## Both devices

| ID | Meaning | Unlocked by |
|---|---|---|
| `core.ping` | Answers `ping` | always offered |
| `device.battery` | Sends `event.battery` | always offered |
| `device.ring` | Rings on `device.ring`, even on silent | always offered |
| `update.hint` | Sends and takes `event.update` (new NectarLink builds) | always offered |
| `files.transfer` | Sends and receives files ([files service](files.md)) | app update |
| `link.open` | Opens web links sent to it ([actions](actions.md)) | app update |
| `task.notify` | Sends or shows watched PC task notifications ([actions](actions.md)) | app update |
| `clip.image` | Accepts images on its clipboard ([clipboard service](clipboard.md)) | app update |
| `clip.no_history` | Keeps a clip out of its clipboard history when the sender asks (`no_history`, [clipboard service](clipboard.md)) | app update |
| `media.control` | Shares its media players for remote control ([media service](media.md); phone: needs notification access) | phone: notification access · desktop: app update |
| `media.remote` | Shows and controls other devices' media players | app update |
| `notify.hide` | Keeps the notifications of apps a PC hides, after `notify.hide` ([notifications](notifications.md)) | app update |
| `chat.messages` | Takes notes in the chat between two devices ([chat](chat.md)) | app update |
| `diag.report` | Answers `diag.ask` with its part of a problem report; shares its log only when its user taps Share ([problem reports](diag.md)) | app update |
| `wifi.join` | Shows its user a Wi-Fi network the other device sends, and adds it when they agree ([Wi-Fi](wifi.md)) | app update (0.1.8) |
| `link.rest` | Lets an idle link rest while a phone's screen is off ([protocol §7.1.1](v0.md#711-a-link-that-rests)) | app update (0.1.8) |
| `link.bluetooth` | Keeps a Bluetooth link up with paired devices, and can be reached over nothing else ([Bluetooth link](bluetooth.md#bluetooth-only)) | phone: Nearby devices · both: Bluetooth, and **Bluetooth when there's no network** (Android, Windows, Linux; 0.1.9) |
| `diag.link` | Answers link test streams (`sink` and `source`, [problem reports](diag.md) §4) | app update (0.1.7) |
| `notify.posted.same_pictures` | Takes `notify.posted.same_pictures`: keeps a notification's picture and avatars across its updates, so they needn't be sent again ([notifications](notifications.md)) | app update (0.1.7) |
| `mirror.volume` | Keeps the phone's sound on the PC at its own volume and shares it both ways: the PC's slider, and the phone's volume keys while its sound plays on the PC (`mirror.volume`, [mirroring](mirror.md)) | phone: Android 10+ or Elevated · desktop: app update |
| `mirror.pointer` | Phone: takes the PC's mouse over the edge of the PC's screen, with a pointer of its own. PC: takes another PC's mouse the same way (`pointer.*`, [mirroring](mirror.md)) | phone: Elevated · desktop: app update (Windows, Linux) |
| `presence.knows-sleep` | Knows devices with `presence.sleeps`: while one isn't connected, no rule runs, nobody is alerted and nothing dials it ([protocol §5.1](v0.md#51-devices-that-sleep)) | app update (0.1.9) |
| `mirror.pointer.edges` | Takes the PC's mouse at its top and bottom edge too, for a PC that has it above or below ([mirroring](mirror.md) §4.1) | app update; offered with `mirror.pointer` |
| `mirror.pointer.motion` | Takes the moves of the PC's mouse as totals, in datagrams, so a lost packet holds up nothing ([mirroring](mirror.md) §4.1.1) | app update; offered with `mirror.pointer` |
| `proximity` | Sends (phone) or follows (PC) whether the phone is near the PC ([proximity](proximity.md)) | app update |
| `mirror.app_profiles` | Distinguishes apps in the phone's secondary Android profiles (`user_id`, `profile_kind`, and `app_user`, [mirroring](mirror.md)) | app update (phone also needs Elevated `mirror.virtual_display`) |
| `camera.screen` | Offered by PCs: feeds a phone's screen mirroring stream into the PC's virtual webcam ([webcam](webcam.md) §4). Phones don't offer it | PC app update (the phone needs only `mirror.capture`) |

> **LocalSend v2.1 LAN interop:** Unpaired LocalSend discovery and file transfer
> (`224.0.0.167:53317` UDP multicast + HTTP/HTTPS `/api/localsend/v2/*` on TCP
> port `53317`, see [protocol §13](v0.md#13-localsend-v21-interoperability-optional-lan-interop))
> is an opt-in local setting (`localsend.enabled`) rather than a paired-session
> capability, because it operates with unpaired third-party LocalSend devices.

## Phone

| ID | Meaning | Unlocked by |
|---|---|---|
| `presence.sleeps` | iPhone: its system stops the app whenever it isn't open, so it isn't connected most of the time and connects by itself when it's opened ([protocol §5.1](v0.md#51-devices-that-sleep)) | always offered by an iPhone, never by Android |
| `notify.mirror` | Forwards notifications ([notifications service](notifications.md)) | notification access |
| `notify.chat_id` | Tells two chats of one name apart: a phone gives each conversation's ID, and refuses a reply or button meant for another chat than its notification shows now ([notifications](notifications.md)) | app update (0.1.8) |
| `notify.live` | Includes live progress, timer, and Android 16 Live Update metadata on mirrored notifications ([notifications service](notifications.md)) | notification access |
| `notify.reply` | Accepts inline replies and actions on notifications | notification access |
| `notify.sensitive` | Forwards notifications Android hides as sensitive (e.g. one-time codes) | Elevated |
| `notify.show` | Shows a paired phone's or tablet's notifications ([notifications service](notifications.md)) | app update |
| `unlock.key` | Holds a wrapped unlock key for a paired Windows PC and releases it after a strong biometric ([unlock](unlock.md)) | app update (Android 11+ with a strong biometric) |
| `input.secure_desktop` | Can answer a Windows PC's administrator prompts: it has a strong fingerprint set up, which each Yes needs ([administrator prompts](administrator-prompt.md)) | app update (Android 11+ with a strong fingerprint) |
| `unlock.linux.key` | Authorizes a paired Linux PC's session-unlock challenge with a biometric-backed signing key ([Linux session unlock](linux-unlock.md)) | Android 11 or newer with a strong biometric |
| `sms.read` | Lists conversations and messages ([messages](sms.md)) | SMS permission |
| `sms.send` | Sends texts when a PC asks ([messages](sms.md)) | SMS permission |
| `sms.sims` | Lists the SIMs it texts from and sends on the one a PC picks ([messages](sms.md)) | SMS and phone permissions |
| `sms.group` | Sends one group text (MMS) to several numbers ([messages](sms.md)) | SMS permission, and a phone that sends MMS |
| `sms.history` | Gives all its conversations page by page and looks through all their texts ([messages](sms.md)) | SMS permission |
| `sms.mark_read` | Marks a conversation's texts read in the phone's messages when a PC asks ([messages](sms.md)) | SMS permission, and notification access or Elevated |
| `sms.mark_unread` | Marks a conversation's latest received text unread in the phone's messages when a PC asks ([messages](sms.md)) | SMS permission and Elevated |
| `sms.delete` | Deletes a conversation or some of its messages from the phone's messages when a PC asks, only after its user chose it ([messages](sms.md)) | SMS permission and Elevated |
| `backup.read` | Lets a PC read its texts, picture messages and call history whole, for a backup; only reads ([backup](backup.md)). A set it may not read is answered as such | app update (each set: the SMS or call log permission) |
| `backup.contacts` | Lets a PC read its contacts whole, as vCards, for a backup; only reads ([backup](backup.md#23-backupcontacts)) | app update (and the contacts permission) |
| `call.state` | Reports incoming and ongoing calls ([calls](calls.md)) | phone permission |
| `call.control` | Answers, declines and silences calls when a PC asks ([calls](calls.md)) | phone permission |
| `call.incall` | Mutes, holds and presses keys on the call in progress ([calls](calls.md)) | Elevated, Android 12+ |
| `call.log` | Lists recent calls ([calls](calls.md)) | phone permission |
| `call.dial` | Places a call or opens the dialer when a PC asks ([calls](calls.md)) | phone permission |
| `call.sims` | Lists its SIMs (`call.sims`) and dials on the one a PC picks ([calls](calls.md)) | phone permission |
| `call.audio` | Carries a call's sound to a PC and the PC's microphone into the call (`call.audio.start`, [calls](calls.md)) | Elevated, Android 13+, and a phone whose audio system allows it |
| `call.audio.app` | Carries an app's voice chat to a PC (`call.audio.app.start`, [calls](calls.md)) | Elevated, Android 13+ |
| `call.audio.test` | Plays a PC's test sound and sends it back, with no call (`call.audio.test.start`): the PC's "Test call audio" ([calls](calls.md)) | app update |
| `contacts.read` | Lists and searches contacts ([contacts](contacts.md)) | contacts permission |
| `clip.write` | Accepts clipboard content from the PC ([clipboard service](clipboard.md)) | app update |
| `clip.share` | Sends the clipboard when the user taps "Send" | app update |
| `clip.read.auto` | Sends clipboard changes automatically, in the background | Elevated |
| `photos.read` | Announces new photos and screenshots, lists albums and items, serves thumbnails, and sends files on request ([photos](photos.md)) | photos permission |
| `photos.stream` | Sends a byte range of a photo or video, so a PC plays a video without copying it first (`photos.read`, [photos](photos.md)) | photos permission (0.1.8) |
| `photos.trash-check` | Says whether it can move photos to its trash: a phone with this and without `photos.trash` can't (unless it offers `photos.delete.ask`), and a PC doesn't offer Move | photos permission |
| `photos.place` | Sends photos and videos with the place they were taken still in them ([photos](photos.md)) | photos permission; on Android 10+ also the media location permission, or All files access on Android 14+ (0.1.8) |
| `photos.trash` | Moves photos and videos to its trash without asking on the phone (`photos.delete`, [photos](photos.md)) | photos permission, All files access, Android 11+, and since 0.1.8 `photos.place` |
| `photos.delete.ask` | Moves photos a PC deletes to the trash only after the user confirms on the phone; `photos.delete` answers `0` at once ([photos](photos.md)) | the Google Play build, and since 0.1.8 `photos.place` |
| `mirror.apps.icons` | Sends sharper app icons a batch at a time (`mirror.apps.icons`), and marks each app in `mirror.apps` with its icon's `icon_rev` ([mirroring](mirror.md) §6) | app update |
| `mirror.apps.uninstall` | Uninstalls an app a PC asks for, answering once it's gone ([mirroring](mirror.md)) | Elevated; Google Play build: once the app list is allowed |
| `mirror.apps.uninstall.ask` | With `mirror.apps.uninstall`: asks the user first in Android's own dialog, so the PC says to confirm on the phone | the Google Play build |
| `mirror.apps.manage` | Looks after its apps for a PC: `mirror.apps.manage`, and turned-off apps in `mirror.apps` when a PC asks for them ([mirroring](mirror.md)) | Elevated |
| `mirror.apps.all` | With `mirror.apps.manage`: lists every app of its main user when a PC asks (preinstalled, without an icon, removed for the user), and takes removing an app for the user and restoring a preinstalled one ([mirroring](mirror.md)) | Elevated |
| `mirror.capture` | Streams its screen (with the system's capture prompt at Basic; [mirroring](mirror.md)) | app update |
| `mirror.pace` | Reports video packets as they arrive, and paces what it sends by those reports ([mirroring](mirror.md) §3) | app update |
| `mirror.decode.hevc` | Decodes H.265 screen-mirroring streams | app update |
| `mirror.input` | Accepts touch, key and scroll input while mirrored | Assist |
| `input.rumble` | Vibrates as a game on the PC asks its controller to, while its Gamepad is open ([remote input](remote.md) §3.1) | app update |
| `mirror.input.mouse` | Takes the PC's mouse as a mouse (`mouse` in `mirror.input`), with hover and its own buttons ([mirroring](mirror.md) §4) | Elevated |
| `mirror.lock` | Takes the `lock` key of `mirror.input` whenever mirroring is on for the PC, not only while it's mirrored or has the PC's mouse ([mirroring](mirror.md) §4) | Assist on Android 9+, or Elevated |
| `mirror.capture.phone` | Another phone or tablet can ask for its screen; its user answers each time ([mirroring](mirror.md) §10) | app update |
| `mirror.view.phone` | Shows another phone's or tablet's screen ([mirroring](mirror.md) §10) | app update |
| `mirror.touch.multi` | Holds several of the PC's fingers down at once (`pointer` on a `mirror.input` touch), injected as one multi-touch gesture ([mirroring](mirror.md)) | Elevated |
| `mirror.screen.pickup` | Lights its own screen, turned off while mirroring, when it's picked up, and tells the PC (`mirror.notice` `screen_lit_here`, [mirroring](mirror.md)) | Elevated |
| `mirror.virtual_display` | Runs apps on displays of their own, shown in windows on the PC ([mirroring](mirror.md)) | Elevated, Android 11+ |
| `mirror.notification_link` | Opens a notification's own screen in its app's window when it's clicked on the PC (`notification_key`, `mirror.open_notification`, [mirroring](mirror.md) §6) | Elevated, Android 12+ |
| `mirror.app_continue` | An app window can go on with what its app has open on the phone, and gives it back when it closes (`continue_open`, [mirroring](mirror.md) §6); Android 12 or newer, with Elevated through the shell helper | app update; offered with `mirror.virtual_display` |
| `mirror.desktop` | Shows its whole desktop (Samsung DeX, Android's desktop mode) in a window, with its apps as windows in it (`app` `app.nectarlink.desktop`, [mirroring](mirror.md) §6); Android 16 or newer, with Elevated through the shell helper, where the phone says it has one | app update; offered with `mirror.virtual_display` |
| `mirror.resume` | Shows a PC again what it saw until the connection was lost, its screen or an app window, without asking anyone, or refuses (`no_prompt`, [mirroring](mirror.md) §2) | Elevated |
| `mirror.run` | Numbers each mirroring it asks for (`run`) and goes by the numbers: a stop, a notice or a stream of an earlier one leaves a newer one alone ([mirroring](mirror.md) §2.2) | app update |
| `mirror.resize.dpi` | Sizes an app window's display by the `dpi` a PC puts in `mirror.resize`, so the PC sends its window's real pixels; a PC sends a phone without it twice the window's logical size and no `dpi` ([mirroring](mirror.md) §2) | app update; offered with `mirror.virtual_display` |
| `mirror.audio` | Streams all audio while mirrored | Elevated |
| `mirror.audio.playback` | Streams audio from apps that allow playback capture | app update |
| `mirror.sound` | Streams its sound on its own, without the screen ([mirroring](mirror.md) §5) | app update |
| `toggles.read` | Shares quick settings state ([toggles](toggles.md)) | app update |
| `toggles.ringer` | Changes the ringer mode between `ring` and `vibrate` ([toggles](toggles.md)) | app update |
| `toggles.volume` | Changes the media volume ([toggles](toggles.md)) | app update |
| `toggles.volumes` | Changes the ring, notification and alarm volumes ([toggles](toggles.md)) | app update |
| `toggles.flashlight` | Turns the flashlight on or off ([toggles](toggles.md)) | hardware flash unit |
| `toggles.dnd` | Turns Do Not Disturb on or off and sets the ringer to `silent` ([toggles](toggles.md)) | Do Not Disturb access or Elevated |
| `toggles.brightness` | Changes the screen brightness ([toggles](toggles.md)) | Modify system settings or Elevated |
| `toggles.auto_brightness` | Turns automatic brightness on or off ([toggles](toggles.md)) | Modify system settings or Elevated |
| `toggles.wifi` | Turns Wi-Fi on or off ([toggles](toggles.md)) | Elevated |
| `toggles.bluetooth` | Turns Bluetooth on or off ([toggles](toggles.md)) | Elevated |
| `toggles.location` | Turns location on or off ([toggles](toggles.md)) | Elevated |
| `toggles.pc_active.opt_in` | Clears `pc_active` itself on disconnect, so a PC sends only changes of whether its user is at it instead of refreshing it every 30 s ([toggles](toggles.md)) | app update |
| `toggles.pc_active.want` | Wants `pc_active` updates right now: "Quiet while you use the PC" is on ([toggles](toggles.md)) | the setting on the phone |
| `storage.read` | Lists folders and reads files in shared storage or picked SAF folders ([storage](storage.md)) | All files access or picked SAF folder |
| `storage.write` | Creates folders, writes/uploads files, renames and deletes entries in shared storage or picked SAF folders ([storage](storage.md)) | All files access or picked SAF folder |
| `storage.thumb` | Returns small JPEG thumbnails for photos and videos in shared storage or picked SAF folders ([storage](storage.md)) | All files access or picked SAF folder (0.1.7) |
| `camera.stream` | Streams a camera for webcam use ([webcam](webcam.md)) | camera permission |
| `camera.controls` | Takes focus, exposure and white balance controls for the camera it streams ([webcam](webcam.md) §5) | camera permission |
| `mic.stream` | Streams its microphone when its user agrees ([mic](mic.md)) | app update (asks for the microphone permission when first used) |
| `media.watch` | Shows a PC's playback streamed to it (Play on phone, [media](media.md) §4) | app update |
| `beacon.proximity` | Judges whether it's near a PC by the PC's Bluetooth beacon ([proximity](proximity.md) §4) | app update |
| `beacon.uuid` | Recognises a PC's beacon sent as a rotating service UUID ([proximity](proximity.md) §5) | app update |
| `beacon.rotating` | Understands rotating beacons and takes the PC's beacon key (`pc.beacon_key`, [proximity](proximity.md)) | app update |
| `beacon.wake` | Wants its PC's beacon: it wakes when the PC is near, or Android is looking for the beacon to set that up, so the PC broadcasts it then ([proximity](proximity.md)) | a phone paired with the PC as a companion device |
| `proximity.ask` | Offers its "When you're away" settings when a PC asks ([proximity](proximity.md) §2.4) | app update |
| `wallpaper.send` | Sends its home-screen wallpaper to a PC that shows it on Home, or why it can't ([wallpaper](wallpaper.md)) | app update (reading it needs All files access on Android 13+, the photos permission before) |
| `camera.capture` | Captures a photo or document scan on request ([Continuity Camera](v0.md#12-continuity-camera-cameracapture)) | camera permission |
| `perm.ask` | Shows its user where to allow what a paired PC asks for (`perm.ask`, [v0 §7.5](v0.md#75-asking-for-permission-permask)) | app update (0.1.7) |
| `os.harmony` | Runs on Huawei's HarmonyOS: the Android-based versions (4 and older), or the Android app layer of HarmonyOS 5 and later. Says what the phone is, unlocks nothing | always offered there (0.1.7) |
| `input.assist_blocked` | The phone's system won't run NectarLink's accessibility service, so Assist can't give `mirror.input`. A PC shows the phone's screen view-only and says why, and doesn't ask the phone to turn on control (#541) | offered on HarmonyOS 5 and later (0.1.7) |

## Desktop

| ID | Meaning | Unlocked by |
|---|---|---|
| `pc.power` | Locks or sleeps on request ([actions](actions.md)) | app update |
| `pc.power.hibernate` | Can hibernate on request now ([actions](actions.md)); not while hibernation is off on the PC | app update |
| `pc.power.shutdown` | Can be shut down on request ([actions](actions.md)); Windows and Linux | app update |
| `pc.power.restart` | Can be restarted on request ([actions](actions.md)); Windows and Linux | app update |
| `pc.power.screen-off` | Can turn its screens off and leave everything else running; the mouse or keyboard turns them back on ([actions](actions.md)) | app update (0.1.7), where that doesn't also sleep the PC |
| `pc.wake` | Shares network adapter addresses (`pc.wake_info`) so a paired phone can wake it with Wake-on-LAN ([actions](actions.md)) | app update |
| `unlock.pc` | Unlocks its locked Windows session with a paired phone ([unlock](unlock.md)) | app update |
| `unlock.pc.from-phone` | Takes `unlock.from-phone` so a paired phone can start a Windows unlock ([unlock](unlock.md)) | app update |
| `unlock.linux.pc` | Requests a biometric signature to unlock a Linux session ([Linux session unlock](linux-unlock.md)) | Linux PAM service and desktop unlock relay |
| `unlock.linux.from-phone` | Takes `unlock.linux.v1.from-phone` so a paired iPhone can start a Linux unlock ([Linux session unlock](linux-unlock.md#starting-from-the-phone)) | offered only while a lock screen waits for the phone, and only to one whose `unlock` toggle is on |
| `photos.show` | Shows a phone's new photos and gallery ([photos](photos.md)) | app update |
| `call.show` | Shows a phone's calls, recent calls and dialer ([calls](calls.md)) | app update |
| `call.silenced` | Shows a silenced ringing call without playing the ringtone again ([calls](calls.md)) | app update (0.1.7) |
| `contacts.show` | Shows a phone's contacts ([contacts](contacts.md)) | app update |
| `sms.show` | Shows a phone's text messages ([messages](sms.md)) | app update |
| `bridge.ios` | Can take an iPhone's notifications, calls, music and battery level over Bluetooth, and tells that iPhone how it stands (`bridge.state`, [Bluetooth](bluetooth.md#an-iphones-notifications)); Windows, Linux | app update (0.1.9) |
| `bridge.ios.calls` | Can be an iPhone's hands-free set over Bluetooth: its calls with their sound, dialing and the keypad ([Bluetooth](bluetooth.md#an-iphones-calls)); Linux | app update (0.1.9), PipeWire 1.4 |
| `doorbell` | Can wake a sleeping iPhone's app over Bluetooth (`doorbell.setup`, [the doorbell](doorbell.md)) | app update (0.1.9) |
| `backup.show` | Keeps a backup of a phone's texts, picture messages and call history ([backup](backup.md)) | app update |
| `backup.contacts.show` | Keeps a backup of a phone's contacts as a file ([backup](backup.md)) | app update |
| `toggles.show` | Shows a phone's quick settings and sends toggle changes ([toggles](toggles.md)) | app update |
| `mirror.view` | Shows a phone's screen ([mirroring](mirror.md)) | app update |
| `mirror.view.ask` | Takes a phone's `mirror.view.ask` and shows its screen as if its own user had asked for it ([mirroring](mirror.md)) | app update |
| `mirror.listen` | Plays a mirrored phone's sound ([mirroring](mirror.md)) | app update |
| `mirror.listen.ask` | Takes a phone's `mirror.listen.ask` and plays its sound as if its user had turned it on ([mirroring](mirror.md)) | app update |
| `mirror.audio.opus` | Plays a phone's sound sent as Opus, about a tenth of the data of PCM ([mirroring](mirror.md) §5) | app update |
| `mirror.capture.pc` | Shows its screen, with its sound, to another PC that asks, once its user agrees ([mirroring](mirror.md) §9) | app update; Windows, Linux |
| `mirror.monitor` | Serves another PC as one more monitor (`MirrorStart.monitor`): its screen pixel for pixel up to 3840, on Wayland also one made for it ([mirroring](mirror.md) §9.2) | app update; Windows, Linux; offered with `mirror.capture.pc` |
| `mirror.capture.sound` | Sends its sound with its screen to a phone that views it and asks (Sound on phone, [mirroring](mirror.md) §2) | app update; offered with `mirror.capture` |
| `mirror.camera` | Streams its webcam, instead of its screen, to a phone that views it (`MirrorStart.camera`, [mirroring](mirror.md)) | Linux |
| `adb.proof` | Shows a phone that this PC has debugging access to it, when the phone asks ([Elevated over USB](elevated-usb.md) §4) | adb on the PC |
| `elevated.usb` | Starts a USB-connected phone's Elevated helper over adb ([Elevated over USB](elevated-usb.md)) | adb on the PC |
| `mirror.displays` | Lists its screens (`mirror.displays`) and shares the one a phone picks (`MirrorStart.display`, [mirroring](mirror.md)) | Windows; Linux on Wayland; offered with `mirror.capture` |
| `mirror.windows` | Lists its app windows (`mirror.windows`) and shares the one a phone picks (`MirrorStart.window`, [mirroring](mirror.md)) | Windows; offered with `mirror.capture` |
| `files.browse` | Lets a paired phone browse and fetch its files | app update |
| `storage.mount` | Mounts a paired phone's shared storage in File Explorer ([storage](storage.md)) | app update |
| `input.inject` | Accepts pointer, keyboard and presentation input ([remote input](remote.md)). A phone or tablet offers it with Elevated, for another phone's touchpad and keyboard (pointer, buttons, wheel, keys and text, no presentation or controller) | app update |
| `input.gamepad` | Plugs in a game controller for a phone's Gamepad ([remote input](remote.md) §3.1) | app update |
| `input.gestures` | Does touchpad gestures from the phone: pinch, three and four fingers ([remote input](remote.md) §3.2) | app update |
| `input.hold` | Keeps keys and mouse buttons down for a phone, and takes Insert, Print Screen, the volume and media keys and signs ([remote input](remote.md) §3.5) | app update; offered with `input.inject`, on Linux where key codes can be sent |
| `input.magnifier` | Zooms its screen with its magnifier from the phone ([remote input](remote.md) §3.3) | app update |
| `input.positions` | Types a key by where it is on the keyboard, so another PC's typing follows this one's own keyboard language ([remote input](remote.md) §3.4) | app update; Windows, Linux; offered with `input.inject` |
| `input.secure_desktop` | A phone was let in, with the code, to answer this PC's administrator prompts, and may control it ([administrator prompts](administrator-prompt.md)) | Windows; the switch in Settings › Control |
| `mirror.pen` | Takes the stylus of a phone viewing its screen as its pen tablet ([mirroring](mirror.md) §4.2); Windows, Linux | app update; offered with `input.inject` (and uinput on Linux) |
| `recorder` | Saves and converts voice recordings from a phone ([recorder](recorder.md)) | app update |
| `send.helper` | Takes a key for an iPhone's share sheet, which then sends without the app ([send-helper](send-helper.md)) | nothing yet: no release offers it |
| `deck.actions` | Shares its Deck layout and live tile state and runs Deck actions ([deck](deck.md)) | app update |
| `pc.audio` | Reports active audio output devices in `deck.state` and accepts `pc.audio.set` volume/mute changes ([deck](deck.md)) | app update |
| `pc.audio.outputs` | Lists its audio outputs with each one's volume and mute while a phone looks (`pc.outputs`), and changes one's volume or mute (`pc.output.set`) ([deck](deck.md) §2.8) | app update |
| `pc.brightness` | Lists its screens with each one's brightness while a phone looks (`pc.backlights`), and changes it (`pc.backlight.set`) ([deck](deck.md) §2.9) | app update; Windows and Linux |
| `pc.radios` | Reports its Wi-Fi and Bluetooth in `deck.state` and turns them on or off for `pc.radio.set` ([deck](deck.md)) | app update; Windows and Linux, where the PC has either radio |
| `camera.virtual` | Receives and decodes a phone's camera stream ([webcam](webcam.md)) | app update |
| `camera.virtual.hevc` | Decodes H.265 webcam streams; without it a phone sends H.264 ([webcam](webcam.md)) | Windows, with an H.265 decoder |
| `mic.listen` | Takes a phone's microphone and plays it into an output ([mic](mic.md)) | app update |
| `media.stream` | Streams a player's picture and sound to a phone that watches (Play on phone, [media](media.md) §4) | app update |
| `addon.vcam` | The virtual camera add-on is installed ([webcam](webcam.md)) | installing the add-on |
| `beacon.uuid` | Broadcasts its Bluetooth beacon as a rotating service UUID ([proximity](proximity.md) §5); macOS | app update |
| `camera.continuity` | Requests and receives Continuity Camera photos and document scans ([Continuity Camera](v0.md#12-continuity-camera-cameracapture)) | app update |


