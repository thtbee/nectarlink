# Screen mirroring (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A PC shows a phone's screen. The phone's user agrees each time (Android
asks, and on an iPhone its user picks the screen); the phone then streams its screen as H.264 or, when both sides support
it, H.265 on a stream of its own,
and its sound, when the PC asks, on another (§5). The PC can also use the
phone with its mouse and keyboard (§4), and open the phone's apps in
windows of their own (§6).

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `mirror.capture` | phone | Shares its screen when its user agrees |
| `mirror.view` | PC | Shows a phone's screen |
| `mirror.view.ask` | PC | Shows a phone's screen when the phone asks (`mirror.view.ask`, §2) |
| `mirror.decode.hevc` | PC or phone | Decodes H.265 screen-mirroring streams |
| `mirror.pace` | PC or phone | Reports video packets as they arrive, and paces what it sends by those reports (§3) |
| `mirror.input` | phone | Takes the PC's mouse and keyboard while mirrored (Assist: an accessibility service the user turns on; Elevated: injected input) |
| `mirror.lock` | phone | Takes the `lock` key while mirroring is on for the PC, even when it isn't mirrored (§4) |
| `mirror.audio.playback` | phone | Shares the sound of apps that allow it while mirrored (Android 10+) |
| `mirror.audio` | phone | Shares all its sound while mirrored (planned, Elevated) |
| `mirror.sound` | phone | Shares its sound on its own, without the screen (`sound_only`, §5) |
| `mirror.virtual_display` | phone | Runs apps on displays of their own, shown in windows on the PC (Elevated, Android 11+) |
| `mirror.notification_link` | phone | Opens a notification's own screen in its app's window (`notification_key`, `mirror.open_notification`, §6; Elevated, Android 12+) |
| `mirror.resize.dpi` | phone | With `mirror.virtual_display`: takes `dpi` on `mirror.resize`, so a PC sizes app windows in real pixels at its own display scaling (§2) |
| `mirror.apps.manage` | phone | Looks after its apps for a PC: App info, Force stop, Clear storage, Turn off and on (Elevated, the main user only; §6.1) |
| `mirror.apps.all` | phone | With `mirror.apps.manage`: lists every app of its main user when asked (`all`), and removes (keeping the data or not) and restores them (§6.1) |
| `mirror.apps.icons` | phone | Sends sharper app icons a batch at a time (`mirror.apps.icons`), and marks each app in `mirror.apps` with its icon's `icon_rev` (§6) |
| `mirror.touch.multi` | phone | Holds several of the PC's fingers down at once (`pointer` on `touch`, §4): Elevated through the shell helper, not the system service or Assist |
| `mirror.input.mouse` | phone | Takes the PC's mouse as a mouse (`mouse`, §4): Elevated through the shell helper, while the phone doesn't refuse its input |
| `mirror.screen.pickup` | phone | Lights its own screen, turned off while mirroring, when it's touched (or a volume key is pressed), and says so with `mirror.notice` `screen_lit_here`: Elevated through the shell helper, where it can read the phone's touchscreen |
| `mirror.app_continue` | phone | With `mirror.virtual_display`: an app window can go on with what its app has open on the phone, and gives it back (`continue_open`, §6; Elevated through the shell helper, Android 12+) |
| `mirror.desktop` | phone | With `mirror.virtual_display`: shows its whole desktop in a window (§6; Elevated through the shell helper, Android 16+, where the phone has one) |
| `mirror.resume` | phone | Shows a PC again what it saw until the connection was lost, without asking anyone (`no_prompt`, §2), offered while Elevated can share the screen or run app windows |
| `mirror.run` | PC or phone | Numbers each mirroring it asks for, and goes by the numbers (`run`, §2.2) |
| `mirror.app_profiles` | phone and PC | Distinguishes owned secondary Android profile apps (`user_id`, `profile_kind`, and `app_user`) |
| `mirror.listen` | PC | Plays a mirrored phone's sound |
| `mirror.volume` | PC or phone | Plays the phone's sound at its own volume, and shares that volume both ways (`mirror.volume`) |
| `mirror.displays` | PC | Lists its screens and shares the one a phone picks (`display`) |
| `mirror.windows` | PC | Lists shareable app windows and streams the one a phone picks (`window`) |
| `mirror.camera` | PC | Streams its webcam to a phone that asks (`camera`; Linux), offered while it has a webcam, before any phone may view it |
| `mirror.capture.pc` | PC | Shows its screen to another PC that asks (§9): Windows and Linux, whether or not one may yet |
| `mirror.monitor` | PC | Serves another PC as one more monitor (`monitor`, §9.2): Windows and Linux |
| `mirror.monitor.phone` | PC | Serves a phone or tablet as a monitor of its own (`monitor`, §9.3): Windows, and Linux where the desktop makes new screens |
| `mirror.capture.phone` | phone | Another phone or tablet can ask for its screen (§10); its user answers each time |
| `mirror.view.phone` | phone | Shows another phone's or tablet's screen (§10) |
| `mirror.capture.sound` | PC | Sends its sound with its screen to a phone that asks (`audio`) |
| `mirror.pointer` | phone or PC | Takes a PC's mouse over the edge of its screen (§4.1): a phone with Elevated, a PC on Windows, Linux or macOS |
| `mirror.pointer.edges` | phone or PC | Takes it at its top and bottom edge too, for a PC that has it above or below (§4.1); offered with `mirror.pointer` |
| `mirror.pointer.motion` | phone or PC | Takes its moves as totals, in datagrams (§4.1.1); offered with `mirror.pointer` |
| `mirror.pen` | PC | Takes the stylus of a phone viewing its screen as its pen tablet (§4.2): Windows, and Linux with uinput |

Both devices must allow it: the `mirroring` device toggle, on by default,
on each side. It is about a phone and a PC; between two phones it says nothing
(§10).

## 2. Control messages

On the control stream.

```
t = "mirror.start"     id = n   b = { max_size: uint, fps: uint, bitrate: uint, ? audio: bool,
                                     ? session: uint, ? app: text, ? app_user: uint,
                                     ? stay_awake: bool, ? screen_off: bool, ? watch: text,
                                     ? sound_only: bool, ? display: uint, ? window: text,
                                     ? no_prompt: bool, ? notification_key: text, ? camera: bool,
                                     ? monitor: { width: uint, height: uint }, ? continue_open: bool,
                                     ? run: uint }
t = "mirror.stop"      id = n   b = { ? session: uint, ? reason: text, ? run: uint, ? shared: bool }
t = "mirror.power"              b = { ? stay_awake: bool, ? screen_off: bool }
t = "mirror.rotate"             b = { ? landscape: bool }
t = "mirror.keyframe"           b = { ? session: uint }
t = "mirror.resize"             b = { session: uint, width: uint, height: uint, ? zoom: uint, ? dpi: uint }
t = "mirror.open_notification"  b = { session: uint, key: text }
t = "mirror.notice"             b = { ? session: uint, code: text, ? run: uint }
t = "mirror.apps"      id = n   b = { ? off: bool, ? all: bool }
t = "mirror.apps"      re = n   b = { apps: [{ pkg: text, label: text, ? icon: bytes, ? icon_rev: text, ? user_id: uint,
                                                ? profile_kind: text, ? off: bool, ? system: bool, ? removed: bool,
                                                ? no_launcher: bool }] }
t = "mirror.apps.icons"      id = n b = { apps: [{ pkg: text, ? user_id: uint }] }
t = "mirror.apps.icons.list" re = n b = { icons: [{ pkg: text, ? user_id: uint, ? rev: text, ? png: bytes }] }
t = "mirror.apps.manage" id = n b = { pkg: text, action: text }
t = "mirror.displays"  id = n   b = { ? want_previews: bool }
t = "mirror.displays"  re = n   b = { displays: [{ id: uint, width: uint, height: uint,
                                                  ? primary: bool, ? preview: bytes,
                                                  ? number: uint, ? name: text, ? virtual: bool }] }
t = "mirror.windows"   id = n   b = { ? want_previews: bool }
t = "mirror.windows"   re = n   b = { windows: [{ id: text, title: text, ? preview: bytes }] }
t = "ok"               re = n
```

Each mirroring is a **session** the PC numbers: 0 (the default) is the
phone's screen; any other is an app window (§6). A missing `session`
means 0, so PCs and phones that predate sessions work as before.

- `mirror.start` (PC → phone): show me your screen, its longer side at most
  `max_size` pixels, at most `fps` frames a second, aiming for `bitrate`
  bits a second, and with `audio` (default false), its sound too. For the
  phone's screen (`session` 0), `stay_awake` keeps the phone's screen from
  timing out while mirrored, and `screen_off` (Elevated) turns the phone's
  physical display panel off while the mirror keeps running. The
  phone answers `ok` once it has asked its user; video follows only if the
  user agrees, and sound only if the phone can (it may share the screen
  without it). Errors: `DENIED` (mirroring is off for the PC),
  `UNSUPPORTED` (no `mirror.capture`).
- `sound_only` (PC → phone, `session` 0 with `audio`, never with `app`,
  `watch`, `stay_awake` or `screen_off`): only the phone's sound, no video
  stream; the PC plays it without a window. Sent only to a phone that offers
  `mirror.sound`; one that doesn't answers `UNSUPPORTED`, so an older phone
  is never asked for its screen instead. `mirror.stop` (session 0) ends it.
- `no_prompt` (PC → phone, with `sound_only`): the sound is only nice to
  have (the PC asks for it with its app windows, §6). A phone that can't
  share it without asking its user (Android's screen-capture prompt, say
  when the Elevated helper can't record) goes without it: it answers an
  error, or ends the sound stream before any sound. A phone from before it
  ignores it and may still ask.
- `no_prompt` without `sound_only` (PC → phone, only to one that offers
  `mirror.resume`): the connection was lost while the PC showed this, it's
  back, and the PC asks by itself, with nobody there who clicked anything. The
  phone asks nobody. It answers `ok` only if this PC saw the same thing until
  the connection was lost, at most 60 seconds ago (the screen, or for an app
  window the same `session`, `app` and `app_user`), nobody stopped it on the
  phone since it began, and the PC needn't ask now. Otherwise it answers an
  error, and only a `mirror.start` without `no_prompt`, from a click on the PC,
  asks its user. An app that the unlocked phone has in front by then stays
  there: the window ends with `mirror.stop`. The PC asks within 45 seconds of
  losing the connection, and not once it was locked or the window was closed.
- `audio` (phone → PC, viewing the PC's screen: `session` 0, no `watch`):
  Sound on phone. The PC sends its sound too, as Play on phone and Phone
  speaker send it, until the view stops. Sent only to a PC that offers
  `mirror.capture.sound`; a phone drops it for any other, and a PC that
  doesn't offer it ignores it, so the screen comes as before. A PC may
  mute its own speakers meanwhile, as it does for Play on phone.
- `watch` (phone → PC, `session` 0 only, never with `app`): Play on phone.
  Show what this PC player plays instead of the PC's screen, after the PC
  offered it with `media.watch` ([media.md](media.md) §4).
- `mirror.stop` (either way): stop. The PC stops reading the video stream;
  the phone stops sharing, restores normal display power, and finishes it.
  A phone ending an app window (§6) may say why in `reason` (at most 300
  bytes), when its app couldn't start: Android's own words, such as
  `Error: Activity class {...} does not exist.` Or its own, when its user was
  asked for the window and didn't answer within 13 seconds: where to tap. It sends this before it
  ends the video stream, and the PC shows it in the window instead of "the
  app closed". A PC never sends `reason`; one from before it ignores it.
- `mirror.sound` (PC → phone, `on`): stop sending the phone's sound to the PC
  so the phone plays it again, or start again. A phone from before this
  message answers `UNSUPPORTED`.
- `mirror.volume` (either way, `level` 0 to 100): how loud the PC plays the
  phone's sound, apart from the PC's own volume (#577). The PC sends it when
  its slider moves and when the sound starts; the phone sends it when its
  volume keys are pressed while its sound plays on the PC on its own. Only
  between devices that both offer `mirror.volume`, with `mirroring` on. Not
  answered.
- `mirror.power` (PC → phone): update `stay_awake` and `screen_off` while
  mirroring the phone's screen (`session` 0). Not answered.
- `mirror.rotate` (PC → phone): turn the mirrored screen to landscape, or back
  to portrait. The phone holds that rotation while it's mirrored (with
  Elevated; without it nothing happens) and lets its own rotation take over
  again when mirroring ends. Not answered; older phones ignore it.
- `mirror.keyframe` (PC → phone): the decoder lost its place; send a
  keyframe next. Not answered.
- `mirror.start` with an `app` and a `max_size` of 4096 or more (a PC with Flex
  mode off): the app's display has the phone's own size and density, so apps
  that work out taps with the phone's density get them right. Other app
  windows, and all of them on phones from before this, are at most 1920 pixels.
- `mirror.resize` (PC → phone): resize an app window's display (`session != 0`)
  to `width × height` pixels. When `dpi` (72 to 1000) is set, the phone uses
  it as the display density, scaled down with the pixels if encoder limits cap
  the size. When `dpi` is omitted (older PCs or Flex mode off), the app draws
  at `zoom` percent (50 to 200; 100 when missing) of the display's usual
  density. A PC sends `dpi` only to a phone offering `mirror.resize.dpi`,
  with its window's size in real pixels (logical size × display scaling), or
  up to twice as many with `dpi` raised by the same factor, which makes text
  sharper at the same size (not at a lighter quality or over the relay). A
  phone without it sizes the display at its own density, so the PC sends it
  twice the window's logical size and no `dpi`, as PCs did before (the core
  refuses a `dpi` to such a phone with `Unsupported`). Not answered; the
  phone sends a new `config` packet on the video stream once its encoder
  restarts at the new size.
- `mirror.listen.ask` (phone → PC): play my sound. Only to a PC offering
  `mirror.listen.ask`, with the phone's `mirroring` switch on there. The PC
  answers `ok` and starts a sound-only `mirror.start` as if its own user had,
  so the phone's consent works as usual; the phone ends it with `mirror.stop`.
- `mirror.view.ask` (phone → PC): show my screen. Only to a PC offering
  `mirror.view.ask`, with the phone's `mirroring` switch on there. No body. The
  PC answers `ok` and sends an ordinary `mirror.start`, as if its own user had
  asked, so everything from there on is the same whoever began: the phone's
  consent, the stream, and `mirror.stop` from either side. A PC that's already
  showing or asking for that phone's screen keeps what it has. A PC takes it
  from a phone or tablet only.
- `mirror.notice` reports a mirroring status to the viewer. A phone sends
  `input_blocked` when it refuses the PC's taps and keys (Xiaomi, Redmi and
  POCO phones do until **USB debugging (Security settings)** is on), and
  `send_needs_assist` when the PC's `send` key only pressed a plain Enter
  because Assist is off, at most once in ten minutes for a session. With
  Assist on, it sends `enter_by_send` when the PC's plain `enter` left its
  text in a box that has a Send button beside it, at most once a minute for a
  session; the PC uses it to ask its user, once, whether Enter should send.
  `asks_first` says that the phone's user has to say yes first: for session 0,
  the answer to a `keyboard_on` it doesn't take (§4); for an app window, that
  nobody answered in time. `cant_ask` says for an app window that the phone has
  no way to ask now. For an app window its `mirror.stop` follows, with a
  `reason` for PCs that don't know these codes. `declined`, for session 0, ends
  a wait for the phone's screen where a `mirror.stop` would end something else
  that is on as session 0: the phone's sound, or the phone's view of the PC. A PC
  sends `pc_capture_failed` for session 0 if it cannot start or continue
  sharing its screen, `pc_secure_screen` when Windows switches to its secure
  desktop (such as a UAC prompt or Ctrl+Alt+Del), `pc_locked` when the lock
  screen holds the secure desktop, and `pc_desktop_back` once the user's own
  desktop returns. From 0.1.9 on a PC also tells a phone, for session 0, how the
  question ended that it answered `DENIED` for: `pc_refused` when its user said
  no to its screen or webcam, when nobody answered, and at once when it doesn't
  ask because of an answer less than a minute ago. A yes is the video stream.
  `pc_capture_failed` follows a `DENIED` that asked nobody. An older PC sends
  neither, so a phone gives up by itself after about a minute.
  `webcam_in_use` and `mic_in_use` say why the PC reset the phone's camera or
  microphone stream: another phone is its [webcam](webcam.md) or
  [microphone](mic.md). A phone offering `mirror.screen.pickup` sends, for
  session 0, `screen_lit_here` when its own screen, turned off for this
  mirroring (`screen_off`), lit because someone touched the phone or pressed a
  volume key, or went to sleep while dark (its power button) and so wakes lit;
  and `screen_lit_alert` when it lit for a call or an alarm. The PC then shows
  the screen on for the rest of that mirroring, sends `mirror.power` with
  `screen_off: false` (an app window's `mirror.power` may have crossed the
  notice), and sends no `screen_off: true` for it unless its user turns it off
  again.
  Viewers ignore unknown codes and send no reply.
- `mirror.displays` (phone → PC): up to 16 screens available to this phone,
  default first. Only to a PC offering `mirror.displays` that shares its
  screen with this phone. The phone names one in `mirror.start`'s `display`
  for a session 0 view of that PC, or omits it for the default. Windows uses
  the main screen at stream start when `display` is omitted. If that screen
  or an explicitly selected screen disappears, the stream ends with
  `pc_capture_failed`. On Linux Wayland the list holds the monitors picked
  in the system's screen sharing dialog: it is empty until sharing starts,
  its IDs last only for that sharing, and a PC may reject an ID it doesn't
  know instead of sharing a different screen. Sizes there may be logical
  rather than physical; the stream's config gives the video size. Older PCs
  may ignore `display`.
  `number` (1 to 99) is what the PC's own display settings show for that
  screen, and `name` the monitor's (at most 128 bytes, one line). Both are left
  out where the PC can't tell; a viewer then counts by the place in the list,
  as before them. `virtual` is true for a screen that only a driver made, with
  no monitor behind it, and false for a real one; only Windows says it, and only when it's sure. A
  viewer that uses the PC as a monitor takes such a screen first when its user
  picked none. Windows says no `number` for any screen unless it knows
  them all. Neither side logs a name.
- `mirror.windows` (phone → PC): at most 64 app windows on a PC that allows
  screen sharing for that phone. The phone can select a window ID in
  `mirror.start`'s `window` for a view-only session 0 stream. Closing the
  window ends the stream. Audio and input are available with entire-screen
  sharing, while a selected app window sends video only.
- `camera` (phone → PC, `session` 0): Camera on phone. The PC's webcam
  instead of its screen, view only and without sound: never with `app`,
  `watch`, `display`, `window`, `audio`, `sound_only`, `stay_awake` or
  `screen_off`. Sent only to a PC that offers `mirror.camera`, which it
  does while it has a webcam and an encoder; any other answers
  `UNSUPPORTED` before checking consent, so it never asks its user and a
  phone never gets the screen instead. It has its own consent, apart from
  the screen's: the `pc_camera` toggle, or "Allow" for this connection;
  otherwise the PC answers `DENIED` and asks its user, as for the screen.
  `pc_camera` allows viewing only: it doesn't list screens or windows, and
  input is refused. The two don't reach each other: turning `pc_mirror` off
  leaves a webcam view running, and a view that stops ends only its own
  one-time "Allow". The PC picks its first webcam
  that can stream, never NectarLink's own virtual one (the phone's camera
  on that PC), and the stream's config gives the picture's size. If the
  webcam can't start or stops (another app took it, or it was unplugged),
  the PC sends `pc_capture_failed`. Input is ignored, as for a window.
- `want_previews` requests PNG thumbnails up to 48 KiB each. Displays and
  windows can be listed without thumbnails when capture is unavailable.

### 2.1 An iPhone's screen

An iPhone offers `mirror.capture` where its app can record the whole screen
(iOS 27 and later), and never `mirror.input`: the PC shows its screen and takes
no taps or keys for it. It uses the messages and the stream of any other phone
and nothing of its own.

- Every start asks its user to pick the screen again. So the PC starts an
  iPhone's screen only when someone asked for it, on either side, and doesn't
  end a stream to start it again in another quality by itself.
- It can't keep its screen on or turn it off for the PC: it ignores
  `stay_awake`, `screen_off` and `mirror.power`.
- If its system stops the app all the same, the connection ends as one of a
  device that sleeps ([v0 §5.1](v0.md#51-devices-that-sleep)), and the mirroring
  with it, on both sides. Waking doesn't bring it back: its user starts it again.

### 2.2 Which one a stop is for

`session` 0 is the phone's screen, its sound alone, its screen as webcam, a PC's
screen, a PC's webcam and Play on phone, one after the other or both ways at
once. A `mirror.stop` for it says none of that, so one that comes late would end
the next one. Between two devices that both offer `mirror.run`, the side that
asks numbers each `mirror.start` with `run`, for any session: always higher than
every one it asked that device for before, also before its app was started again
(the microseconds since 1970 do).

- **The number comes back** in every config packet of the picture's and the
  sound's stream (§3, §5), in `mirror.stop` in both directions, and in a
  `mirror.notice` that is about one mirroring only. A stop from the device that
  was asked, whose screen or sound it is, has `shared: true`: the number is then
  the receiver's own.
- **One rule for both sides.** A stop with a `run` ends the mirroring with that
  number and those before it, in the direction it was asked in. What was asked
  for since stays, and so does what goes the other way. The receiver remembers a
  stop whose start it hasn't handled yet and doesn't begin that one any more; with
  the connection it forgets the other side's numbers. A
  notice about a number below the newest is dropped, and a stream whose number
  isn't the one that's waited for is refused.
- **Without a `run`**, a stop, a notice or a stream means whatever is on or
  waited for as that session, in both directions, as with a device from before
  this. A stop by a person at either device, for all that goes on between the
  two, is sent like that.
- **A number stands for one mirroring.** A `mirror.start` for something else under a
  number that's known already begins nothing.
- **It never allows anything.** Who may see what is decided as if it weren't
  there. "Allow once" for a PC's screen or webcam ends with the view it was given
  for: when that one's number is stopped, or when the other of the two or Play on
  phone takes its place.
- **It holds nothing back.** What a device's own user ends, a lock or a lost
  connection ends everything, whatever its number. A question on either device
  goes away with the number it was asked for.
- A phone answers a stop for an app window with a `run` once the window is
  closed, so the PC can open it again right then.
- An app window keeps its `session` when it starts over or comes back after a
  lost connection (`no_prompt`), and gets a new `run`. The phone compares the
  session and the app then, not the number.

Between two phones (§10) there are no numbers.

## 3. The video stream

The phone opens a bidirectional stream with the header
`{ svc: "mirror", op: "video", v: 1 }` (v0 §4), then writes packets until
it stops. The PC finishes its side, or stops reading, to end the stream.
It writes nothing else, unless both devices offer `mirror.pace`: then it
writes one byte (any value) per packet it has read, config packets included,
and the phone keeps its video from getting more than 250 ms ahead of those
reports beyond a round trip. A device from before `mirror.pace` must not be
sent reports: it reads at most 64 bytes back, then takes the stream as ended.
A PC sharing its screen with a phone does the same, the other way round.

Each packet is:

```
u32 length (big-endian; counts everything after it)
u8  kind      // 0 config, 1 frame, 2 keyframe
u64 time      // capture time in microseconds, big-endian (only differences mean anything)
    data
```

- **config**: the stream's format, CBOR `{ codec: "h264" | "h265", width: uint,
  height: uint, ? session: uint, ? display: uint, ? run: uint }`. First, and
  again whenever it changes (the phone turned). A PC sharing its screen puts in
  `display`, the screen it shows (an `id` from `mirror.displays`): after the
  phone asks for another screen, it drops frames whose format names a
  different one, even if that format came after it asked. Without `display`
  (an older PC) the phone takes the first format sent after it asked. Older
  phones ignore it.
- **frame**: one H.264 or H.265 access unit (Annex B) that depends on earlier ones.
- **keyframe**: an access unit that starts fresh (an IDR/IRAP picture), with
  the codec's parameter sets before it (SPS/PPS for H.264; VPS/SPS/PPS for H.265).

Packets are at most 8 MiB, and on a stream of sound (mirroring, the microphone, a
call) at most 64 KiB. Video is BT.709, limited range.

The PC can also send its screen to the phone using the same packet format.
It uses H.265 when the phone advertises `mirror.decode.hevc` and the PC's
HEVC encoder starts successfully; otherwise it uses H.264. If the codec changes
during a stream, the sender sends a new config packet.

## 4. Input

```
t = "mirror.input"   b = { type: "touch", action: "down" | "move" | "up", x: float, y: float, ? pointer: uint }
                   | { type: "scroll", x: float, y: float, dx: float, dy: float, ? page: bool }
                   | { type: "key", key: text }
                   | { type: "text", text: text }
                   | { type: "gamepad", buttons: uint, lx: int, ly: int, rx: int, ry: int, lt: uint, rt: uint }
                   | { type: "mouse", x: float, y: float, ? buttons: uint, ? dx: float, ? dy: float, ? away: bool }
```

Sent by the PC, not answered (input is only worth it right away), and
only to phones that offer `mirror.input`. Positions are fractions of the
screen as the phone shows it now (0 at the left or top, 1 at the right or
bottom), so they hold at any size and rotation.

- `touch`: one finger. At Elevated, the phone injects each down, move and
  up as it comes, so dragging is live. At Assist, Android plays a gesture
  whole, so the phone turns each down and up into a tap (barely moved), a long
  press (held 450 ms or more) or a swipe along the way it went, when it
  comes up.
- `pointer` (0 to 9, left out for 0): which finger, for several down at
  once, as key mapping in games holds them (#739). Each finger has its own
  down, moves and up. A PC sends fingers other than 0 only to a phone that
  offers `mirror.touch.multi`; phones from before it would read them all as
  one finger, and both sides drop a `pointer` above 9. The phone injects one
  gesture: the first finger down is `ACTION_DOWN`, more are
  `ACTION_POINTER_DOWN`, every move carries every finger, one of several
  lifting is `ACTION_POINTER_UP` and the last `ACTION_UP`. A finger held
  sends nothing until it moves or lifts, so the phone never lifts one for
  being quiet; it lifts every finger still down when that mirroring ends
  (`mirror.stop`, or the link dropping) and when its helper's connection
  closes.
- `scroll`: the mouse wheel at a point, in notches (positive: down or
  right); the phone swipes the other way. A touchpad sends parts of a notch.
  At Elevated the phone plays it as a finger that goes down at the point,
  follows the turns 64 dp a notch and is taken away 100 ms after the last one,
  so it never taps, flings or holds. With **Scroll apps like a finger** off on
  the phone, over a slider that its accessibility service sees, in an app that says it's a game, while the PC holds a finger down
  and through the system service, it is Android's own mouse wheel event. The PC
  sends the same either way.
- `mouse`: the PC's mouse as a mouse, for apps that know one (#1856). Only to
  a phone that offers `mirror.input.mouse`; phones from before it can't read
  the message. Always the whole mouse, never a change: where it is, every
  button held (`buttons`: 1 left, 2 right, 4 middle, left out for none) and the
  notches the wheel turned (`dx`, `dy`, positive: right or down, left out for
  0). `away` says that it left the picture; it then holds and turns nothing.
  The phone injects what Android makes of a mouse plugged into it: hover while
  no button is down, one press from the first button down to the last one up,
  each button with its own press and release inside it, and the wheel. When the
  mirroring ends, or its helper's connection closes, the buttons come up. A
  finger that goes down takes the mouse away, and a button that goes down lifts
  the fingers, as Android takes one of the two at a time. Without this
  capability, and by default, a PC sends `touch` and `scroll`.
- `page` on a `scroll` (left out for false) is a whole page, down for a
  positive `dy` and up for a negative one (#1633). At Elevated the phone plays
  it as one finger's swipe, start to end, before any input after it: it starts
  at the point as far as there's room, and lifts while it moves, so an app with
  pages of its own turns one and a list moves about a page. The phone times it,
  so the network doesn't change its speed. `dy` is about a page in notches, for
  phones from before `page`, which turn the wheel by it, and for Assist.
- `key`: `back`, `home`, `recents`, `notifications`, `lock`, `enter`, `backspace`,
  `delete`, `left`, `right`, `up`, `down`, `tab`, `copy`, `cut`,
  `select_all`, `send`, `keyboard_on` or `keyboard_off`. Others are dropped (so
  phones from before `copy`, `cut` and `select_all` ignore them). `copy`,
  `cut` and `select_all` act on the focused text field. `send` presses the focused field's action through the
  accessibility service, or is a plain `enter` without it. `keyboard_on` and `keyboard_off` mark
  when a PC starts or stops typing on the phone (`session` 0) without
  opening a video stream; the phone shows a banner with a button to stop it
  (which sends `mirror.stop` for `session` 0 back to the PC).
- `text`: typed text (at most 4 KiB), into the focused text field. When the
  accessibility service (`InputService`) is running, non-ASCII / Unicode
  text is inserted directly into the focused editable node; at Elevated
  without the accessibility service, ASCII/Latin text is typed as key events
  and non-ASCII text is pasted via the phone's clipboard (`KEYCODE_PASTE`).
- `gamepad`: controller state forwarded from the PC's connected gamepad
  (e.g. XInput). `buttons` is a 16-bit XInput-compatible button bitmask
  (D-pad up/down/left/right, Start, Back, L3, R3, LB, RB, Guide, A, B, X, Y);
  `lx`, `ly`, `rx`, `ry` are signed 16-bit thumbstick axes (`-32768..=32767`);
  `lt` and `rt` are unsigned 8-bit trigger axes (`0..=255`). At Elevated,
  the phone injects matching `KeyEvent` (`SOURCE_GAMEPAD`) and `MotionEvent`
  (`SOURCE_JOYSTICK`) inputs on the target display.

A phone takes `mirror.input` for `session` 0 only:

- while it streams its screen to that PC (not just its sound);
- between an accepted `pointer.enter` from that PC and `pointer.leave`;
- `text`, and every `key` but `notifications` and `recents`, between
  `keyboard_on` and `keyboard_off`, while the phone shows that this PC types;
- `key` `lock` at any time, on a phone that offers `mirror.lock`. The PC's
  shortcut for it sends it to a phone without that only while one of the
  above holds.

With **Ask before sharing my screen** on for that PC (as it is for one paired
since 0.1.8 until its user chooses otherwise), the second and third
count only while the first holds: the phone refuses `pointer.enter` with
`UNSUPPORTED` and `msg` "asks before sharing its screen", which a PC tells its
user (an older one reads it as any other `UNSUPPORTED`), and answers
`keyboard_on` with `mirror.notice` `asks_first`. For a PC from before that code
`mirror.stop` follows, unless something else is on as session 0, or the PC waits
for the phone's screen, which it would end.

While one of NectarLink's own screens is in front on the phone, only `back`,
`home`, `recents`, `lock`, `keyboard_on` and `keyboard_off` go through, and
`pointer.move` moves without its buttons, as a `mouse` that only moves does. The phone says so on its screen. An
answer to one of the phone's questions within 2 s of that PC's own tap doesn't
count. Neither holds for a PC that shows it has USB debugging access to the
phone (`adb.prove`, [Elevated over USB](elevated-usb.md) §4): its taps and keys
go through on those screens, and its answers count. Phones before 0.1.8 took input whenever mirroring was on for the PC.

The desktop app maps the left button to a finger, right-click to Back,
middle-click to Home (unless **Real mouse in apps** is on and the phone takes a `mouse`), Ctrl+C to syncing the phone's clipboard back to the PC,
and Ctrl+V to syncing the PC's clipboard (`clip.set`) and pasting/typing into
the phone. Dragging and dropping files onto the mirror canvas sends them to
the phone via the `files` service (`files.offer`). The app also offers a
**Type on phone** bar on Home (and in the Command Palette) to type on the
phone with the PC keyboard without mirroring its screen.

### 4.1 A PC's mouse over the edge of its screen (`pointer.*`)

A PC moves its mouse onto a device beside it (#107, D432): a phone that
offers `mirror.pointer` (with Elevated, which adds a pointer of its own), or
another PC that offers it (Windows, Linux and macOS).

```
t = "pointer.enter"  id = n  b = { edge: "left" | "right" | "top" | "bottom", y: float32,    ; y: 0..=1 along that edge
                                       ? motion: uint32 }                                 ; §4.1.1
t = "pointer.enter"  re = n  b = { width: uint, height: uint, scale: float32 } ; pixels, and pixels per count
t = "pointer.move"           b = { dx: int, dy: int, buttons?: uint8, wheel?: int8 } ; no reply
t = "pointer.where"  id = n  b = {}
t = "pointer.where"  re = n  b = { x: float32, y: float32 }          ; pixels of that screen
t = "pointer.leave"          b = {}
```

- `edge` is the receiver's edge facing the PC: the pointer comes in there,
  `y` of the way along it, and goes back when it's pushed against it again.
  `y` counts from the top on a left or right edge, and from the left on a top
  or bottom one: a phone above the PC gets its mouse at its `bottom`. Those two
  go only to a device that offers `mirror.pointer.edges`, since one from before
  them can't read the message. The
  PC counts where the pointer is from the moves (`dx`, `dy` in counts, at
  most 4096 each) and asks `pointer.where` only when it seems to be back at
  that edge.
- The receiver answers `pointer.enter` once its pointer is on that edge, `y`
  of the way along it (`y` × (`height` − 1) pixels, or `width` on a top or
  bottom one), and checked there where it
  can say: the PC counts from that point, so a pointer left anywhere else is
  off from the first move. A PC splits a longer move than 4096 counts rather
  than dropping the rest, and the PC's cursor comes back as far along its own
  edge.
- `buttons` is the buttons held (1 left, 2 right, 4 middle); `wheel` is whole
  notches, positive forward.
- A phone takes it while `mirroring` is on for that PC. A PC takes another
  PC's mouse only while `remote_input` is on for it: the first
  `pointer.enter` while it's off is `DENIED` and asks the user once, like
  `remote.check`. Keys to a PC go as `remote.input` ([remote.md](remote.md)),
  by their position where it offers `input.positions` (§3.4 there);
  to a phone, as `mirror.input` `key` and `text`. Page Up and Page Down go to a
  phone as one `mirror.input` `scroll` each, at the pointer, with `page` set
  unless a mouse button is held. The PC leaves 600 ms from one to the next, so
  the app's page settles in between.
- One mouse at a time. While one PC's mouse is on the device, `pointer.enter`
  from another one is `POINTER_BUSY`, until the first sends `pointer.leave` or its
  session ends, also when a new session from that PC replaces it. Only one that comes through a cable
  while the last one still works moves the link: the mouse stays, and its moves go on as
  `pointer.move`. A PC that lost the last one meanwhile sends `pointer.leave` first; the same PC may enter again. A PC whose own mouse is on another
  device, or on its way there, answers the same, so two PCs that reach for each
  other never swap theirs, and a PC doesn't send its own mouse to a third device while
  another one's is on it. To the PC whose mouse is on it, it may: since 0.1.9 a PC whose
  mouse is on the very PC that sends `pointer.enter` brings it home first (`pointer.leave`)
  and then lets the other in, so either mouse moves the one pointer. An older one answers
  `POINTER_BUSY`, and both stay as they are. Moves that software makes never count as a push. An
  older PC reads the code as any failure and keeps its mouse. A PC from before
  this (0.1.7) lets a second mouse take over, and then answers the first one's
  `pointer.where` with `NOT_FOUND`: from a PC that means its mouse is gone, not that
  the device can't say. A PC that gets no answer to `pointer.enter` in time sends
  `pointer.leave`, as the mouse may have been let in.
- A PC places its cursor rather than nudging it (`scale` 1), so its pointer
  speed doesn't change the distances counted, and lets go of any held button
  on `pointer.leave` or when the session ends. A phone does too, and lifts any
  finger that PC had down.
- A PC with several screens works out where the pointer goes on them itself
  (#1450), so the other PC needs nothing new: `width` and `height` are all its
  screens together, at most 16384 each way, and `y` is that far along them. The
  pointer comes in on the outermost screen there, or the nearest one,
  and a count is a pixel of the main screen, more or less on one with other
  scaling. `pointer.where` answers with the edge facing the other PC only when
  no screen is further out there, and never with the same place twice
  in a row elsewhere: that would read as a pointer that's stuck. The screens
  can change while the mouse is there; the answers stay on the `width` and
  `height` it came in with.

#### 4.1.1 Its moves as totals (`mirror.pointer.motion`)

On the control stream one lost packet holds up every move behind it. A PC
sends a device that offers `mirror.pointer.motion` a `motion` in its
`pointer.enter`, a number for this visit, and then no `pointer.move`:

```
datagram = 0x03, motion                              ; at most 128 bytes of CBOR
motion = { visit: uint32,                            ; the `motion` of pointer.enter
           n: uint32, after: uint32,
           x: int32, y: int32,                       ; counts since the mouse came in
           ms: uint32 }                              ; when sent, the PC's steady clock
t = "pointer.motion"  b = motion                     ; the same on the control stream; no reply
t = "pointer.act"     b = { n: uint32, x: int32, y: int32, ? buttons: uint8, ? wheel: int8 }  ; no reply
```

- `x` and `y` are how far the mouse has gone since `pointer.enter`, wrapping
  around, so the next move makes up for a lost one. `n` counts both kinds of
  message together, from 1. A device drops a `motion` whose `n` isn't
  above the newest it has, or of another `visit`.
- A button or the wheel goes as `pointer.act`, with `buttons` and `wheel` as in
  `pointer.move`. The device first moves the pointer all the way to its `x`
  and `y`, whatever came of the moves, and then presses. `after` is the `n` of the
  last `pointer.act` before a `motion` (0 for none): one that comes before it
  waits for it. So a click never lands ahead of the moves before it, nor a
  move ahead of its click.
- Before a key or other input that follows moves, the PC sends a
  `pointer.act` that changes no button.
- The PC sends its last `motion` once more on the stream, as `pointer.motion`,
  before `pointer.where` and once the mouse has stood still for 30 ms. It sends every
  `motion` that way where the connection takes no datagrams.
- A device takes them under the same conditions as `pointer.move`. Those that
  come while it may not are gone: they aren't made up for later.

A PC sends at most 250 moves a second either way, merging what a faster mouse
reports, and sends what it holds at once before a click, the wheel or a key.

### 4.2 A phone's stylus as the PC's pen (`mirror.pen`)

A phone or tablet viewing a PC's screen (`session` 0, no `watch` or
`window`) draws on it with its stylus as the PC's pen tablet: pressure,
tilt, hovering, the eraser end and the side buttons. Fingers keep sending
`mirror.input` as before.

Pen reports travel only in QUIC datagrams, after the one-byte channel tag
`0x02` (`remote.*` input is `0x01`), at most 1 KiB of CBOR:

```
report = { seq: uint32, samples: [1*8 sample] }      ; the last sample is number seq
sample = { x: float32, y: float32,                   ; 0..=1 of the screen shown
           contact: "away" | "hover" | "touch",
           ? tool: "pen" | "eraser",                 ; left out for pen
           ? pressure: float32,                      ; 0..=1, 0 unless touching
           ? tilt_x: float32, ? tilt_y: float32,     ; degrees, -90..=90
           ? buttons: uint8,                         ; 1 nearer the tip, 2 the other
           time_us: uint64 }                         ; when measured, phone's steady clock
```

- Every sample is the whole pen, never a change. `tilt_x` and `tilt_y` are a
  W3C `PointerEvent`'s `tiltX` and `tiltY`: positive when the pen's top leans
  right, and towards the user; both 0 when the pen can't tell.
- `time_us` is when the phone measured the sample, in microseconds of its
  own steady clock (Android: the `MotionEvent`'s event time), from any
  start. The PC plays each sample back at that pace rather than as it
  arrives: it matches the two clocks by the quickest samples have come over
  the last 2 s, and holds every sample for the jitter that 99% of them have
  had on top of that (at least 2 ms, at most 30 ms). A stroke on the PC is
  then the stroke on the phone, later by that delay, with its spacing kept.
  Within a stroke the delay moves gradually (the pen's time stretched by at
  most 25% or squeezed by 5%); during a pause of 40 ms or more it moves at
  once. A sample later than its time goes out as it comes, in order. A
  sample timed up to 100 ms before the one ahead of it counts as measured
  with it; a clock that steps back further, or jumps 10 s or more (a
  restart), is matched again.
- Samples are numbered one after another (wrapping at 2³²), and each report
  carries the new samples with up to 3 sent just before, so one lost report
  costs nothing. A receiver applies only the samples newer than the newest it
  has, and starts over when the numbers jump far back (the phone's app
  restarted).
- While the pen is near (`hover` or `touch`), the phone repeats its newest
  report every 50 ms even when the pen is still, and sends `away` twice more
  after it leaves. A PC that hears nothing from a near pen for 300 ms lifts it,
  so a phone that drops off never leaves the pen pressed.
- The phone sends reports only to a PC that offers `mirror.pen`. The PC takes
  them from a phone it shares its screen with, while that phone views the
  whole screen, under the same `remote_input` toggle as
  [remote input](remote.md): while it's off, reports are dropped and the user
  is asked once, when the pen first comes near. Their samples still count as
  seen, so none of them is played once the toggle is on. It drops reports
  beyond a burst of 250 and 1000 a second.
- A phone with a stylus sends one `away` sample once the PC's screen shows,
  before the pen comes near: the PC readies its pen then, so the first
  stroke isn't lost while the system takes in a new device.
- The PC lifts the pen and lets its device go when that screen's viewing
  ends. On Linux it places
  it with a virtual tablet (`uinput`, absolute axes the screen's shape) that
  libinput hands to apps as a real pen: a touch counts from a little
  pressure, so the lightest stroke still draws. On Windows it's a synthetic
  pen (`CreateSyntheticPointerDevice`) on the screen shown, in its physical
  pixels, that apps get through Windows Ink: pressure 1 to 1024 while
  touching, tilt in whole degrees, either button as the barrel button, the
  eraser as the pen inverted. A tip lifting into hover stays in range on its
  up frame, so apps keep the brush outline. Windows may drop a pen it hasn't
  heard about for a while, so the PC shows a pen held still again every
  50 ms. The pen lasts for the viewing session (up to a minute without a
  word from the phone), and on Windows' secure desktop it's lifted at once.

## 5. Sound

When the PC asked for it, the phone opens a second stream with the header
`{ svc: "mirror", op: "audio", v: 1 }`, with packets as in §3:

- **config**: the sound's format, CBOR `{ codec: "pcm_s16le", rate: uint,
  channels: uint, ? run: uint }`: 16-bit little-endian PCM, channels interleaved, 8 to
  96 kHz, mono or stereo. First, and again if it changes.
- **frame**: a few milliseconds of sound (Android sends 10 ms of 48 kHz
  stereo, 1,920 bytes), whole sample frames only.

To a PC that offers `mirror.audio.opus` (since 0.1.7, #1043), the phone may
send Opus instead: the config is `{ codec: "opus", rate: 48000, channels:
1 or 2 }`, and each frame is one Opus packet (RFC 6716, no Ogg framing).
Android encodes 20 ms packets at 128 kbit/s, about 16 KB/s against PCM's
190 KB/s, with its own Opus encoder (Android 10 and later). A phone without
one, and any PC that doesn't offer `mirror.audio.opus`, keeps PCM. Each
packet's time is when its first sample was captured, as with PCM, so the
silences the phone leaves out still show as gaps. The PC decodes Opus with
libopus and plays it like PCM; a packet it can't decode is skipped. A PC that
gets an Opus config without offering `mirror.audio.opus` ends the stream. The
microphone and calls always stay PCM.

A PC that doesn't offer `mirror.listen` resets the stream. The stream ends
with the video: when either side stops mirroring, or the connection drops.
With `sound_only` there's no video: the sound stream is all there is, and
it ends when either side stops or the connection drops.

On Android, the sound is what apps play (media, games, and apps that don't
say otherwise), captured with the screen share's consent and the
permission to record audio, which the phone asks for the first time a PC
wants the sound. Apps that don't allow playback capture, and calls, aren't
heard. Sharing all sound (`mirror.audio`) is planned for Elevated.

While mirroring, the phone's own speaker keeps playing with playback
capture, and the PC can mute its copy. Through Elevated the sound comes
from the remote submix, which takes it off the speaker. With only the sound
(`sound_only`), the phone turns its media volume to 0 for playback capture
and gives it back afterwards: a loopback capture is fixed volume, so the PC
still gets it at full level.

## 6. App windows

With `mirror.virtual_display`, a PC can open one of the phone's apps in a
window of its own, beside whatever the phone's screen shows:

- `mirror.apps` (PC → phone) lists the apps that can open: launchable ones,
  by name, each with its package name, optional Android secondary profile
  `user_id` (1 to 100,000 for owned unlocked work, clone, or OEM twin apps;
  omitted for the main user 0) and `profile_kind` (`"work"` or `"clone"`),
  and a small PNG icon (at most 8 KiB; at most 500 apps, and icons may be left
  out to keep the answer small). Since 0.1.7 the phone keeps all the icons
  under 768 KiB by drawing the biggest ones smaller, so every app keeps one;
  before, the apps at the end of a long list went without. Secondary
  profiles are sent only when both sides offer `mirror.app_profiles`, and
  exclude Private Space, quiet-mode or locked profiles, Guests, and other
  device users. The whole answer always
  fits in one frame: past 1 MiB less 16 KiB, the phone leaves out icons, from
  the end of the list, then apps. Errors: `DENIED`, `UNSUPPORTED` (neither
  `mirror.virtual_display` nor `mirror.apps.manage`).
- The icons in `mirror.apps` are small, to keep the whole list in one frame.
  A phone offering `mirror.apps.icons` also gives each app an `icon_rev` (1 to
  32 lowercase hex digits) that changes when its icon does, and a PC asks it
  for the sharper icons it doesn't have yet:
- `mirror.apps.icons` (PC → phone, only to a phone offering it) names 1 to 16
  apps by `pkg` and, for a secondary profile, `user_id`. The answer,
  `mirror.apps.icons.list`, has one entry for each app asked for (once for one
  named twice, a `user_id` of 0 as none): `png`, at most 96 × 96 pixels and
  48 KiB, so a full batch fits in one frame, and its `rev`. An entry without
  them is an app the phone has no icon to send for: it isn't installed, say,
  its icon isn't the listed one any more (the next `mirror.apps` has the new
  `icon_rev`), or it's a secondary profile's and both sides don't offer
  `mirror.app_profiles`. A PC ignores entries it didn't ask for, and an icon
  or a `rev` outside these limits. Errors: `DENIED` (`mirroring` is off for
  the PC), `UNSUPPORTED` (no `mirror.apps.icons`), `BAD_MESSAGE` (no apps,
  more than 16, or one that isn't a package).
- `mirror.start` with `app` (a package name), optional `app_user` (for a
  listed secondary profile when both sides offer `mirror.app_profiles`), and a `session` other than 0
  runs that app on a display of its own and streams it like the screen,
  with no prompt (Elevated was the user's consent). Its video stream's
  config packets carry `session` (the config's CBOR gains `? session:
  uint`). Sound isn't sent for app windows. `BAD_MESSAGE` when `app`,
  `app_user`, and `session` don't go together; `UNSUPPORTED` if `app_user`
  is set without `mirror.app_profiles`.
- `mirror.input` gains `? session: uint`: input for an app window goes to
  its display. App windows take input whenever the phone offers
  `mirror.virtual_display`; the screen still needs `mirror.input`.
- `mirror.resize` with `session`, `width`, `height`, and optional `dpi`
  resizes that window's virtual display (clamped to even dimensions within
  encoder limits, scaling `dpi` down by the same ratio when capped) and
  restarts its encoder, sending a new `config` packet and keyframe so the app
  re-lays out at the new size and density.
- `notification_key` on `mirror.start` with `app` (at most 256 bytes; only
  to a phone offering `mirror.notification_link`, which others ignore): the
  window opens because its user clicked this notification (Android's
  `StatusBarNotification.key`) on the PC. Once the app is on its display,
  the phone sends the notification's content intent to that display, so
  the window shows the conversation or screen it's about, and clears the
  notification if a tap would have. It does this only for an activity
  intent of the window's own app and user, on Android 12+, and never on the
  phone's own screen. When it can't (the notification is gone, or Android
  refuses), the app stays as it started.
- `continue_open` on `mirror.start` with `app` (only to a phone offering
  `mirror.app_continue`, which others ignore): when the app is open on the
  phone's own screen, in full screen, the window takes that over instead of
  starting the app beside it. When the window closes, the app goes back to the
  phone, behind what the phone shows then. When there's nothing to take over,
  the app starts as without it. `BAD_MESSAGE` without `app`.
- `app` `app.nectarlink.desktop` (only to a phone offering `mirror.desktop`;
  the core refuses it to any other with `Unsupported`) stands for the phone's
  own desktop: Samsung DeX, or Android's desktop mode. The phone makes a display
  with its bars and home screen on it, has apps open there as windows, and
  streams it like an app window. Everything about app windows holds for it:
  sessions, `mirror.resize` (always with `dpi`), input and the end. The PC sends
  a `mouse`, which such a phone always takes. `BAD_MESSAGE` with `app_user`,
  `continue_open` or `notification_key`. When the desktop doesn't come up,
  the phone's `mirror.stop` has one of these as its `reason`, for the PC to say in
  its own language; any other means only that it didn't open:

  | `reason` | What happened |
  |---|---|
  | `desktop_no_display` | Android refused the display |
  | `desktop_no_windows` | Android keeps apps full screen on it |
  | `desktop_no_home` | Nothing showed on it within 8 seconds |
  | `desktop_locked` | The same, on a locked phone |
  | `desktop_closed` | It was there, and is gone with the apps on it |

  When the connection is lost, the phone keeps the display and its apps for 60
  seconds, sending nothing, and the PC's next `mirror.start` for the same
  `session` goes on with them. With `no_prompt` it never makes a new desktop: it
  answers an error when the one from before is gone. `mirror.stop` with that
  window's `run` closes the desktop at once.
- `mirror.open_notification` (PC → phone, only to a phone offering
  `mirror.notification_link`): the same for a window `session` that's
  already open. Not answered; ignored for a window that isn't open.
- `mirror.stop` and `mirror.keyframe` with a `session` are about that
  window; stopping one closes the app's display (the app closes with it).
  When the app closes its last activity on the phone, the phone finishes
  that session's video stream. When the app never started, it first sends
  `mirror.stop` with the `reason` Android gave (§2).

On Android, the Elevated helper (running as the shell user) makes a
virtual display for each window with its display IME policy set to hide the
soft keyboard, attaches an H.264 encoder drawing from it, and starts the app
there; the phone shows a notification while any app window is open, with a
button to close them all.

### 6.1 Looking after the phone's apps

With `mirror.apps.manage`, a PC can do what the phone's App info screen does
to one of its apps. A phone offers it only with Elevated and only to its main
user (Android user 0), even when it can't open apps in windows (Android Go):
it then answers `mirror.apps` for this alone.

- `mirror.apps` with `off: true` (PC → phone, only to a phone offering
  `mirror.apps.manage`) also lists launchable apps of the main user that are
  turned off, each with `off: true`, so the PC can offer to turn them on. A
  phone sends them only when asked, and a PC never opens one. Without
  `off`, or from a phone that predates it, the answer is as before. Turned-off
  apps of other profiles are never listed.
- `mirror.apps` with `all: true` (PC → phone, only to a phone offering
  `mirror.apps.all`) lists every app of the main user instead: preinstalled
  ones and ones without a home screen icon too, turned off and removed ones,
  at most 2000, without icons (the usual list has them). Each is marked:
  `system` (it came with the phone), `removed` (removed for the user: a
  preinstalled app the phone keeps a copy of, or an app uninstalled with its
  data kept), `off` and `no_launcher` (no home screen icon, so it doesn't
  open in a window). The PC sends `off: true` with it, so a phone that
  ignores `all` still answers a list the PC can use. The marks travel only
  when set; older PCs ignore them, and get none, since they never ask.
- `mirror.apps.manage` (PC → phone) does `action` to the app `pkg` of the
  main user. Actions:

  | `action` | What the phone does | Needs the switch |
  |---|---|---|
  | `info` | Opens the app's App info screen on the phone | No |
  | `force_stop` | Stops the app | No |
  | `clear_data` | Clears the app's storage: its accounts, settings and files | Yes |
  | `off` | Turns the app off (`pm disable-user`) | Yes |
  | `on` | Turns it on again | Yes |
  | `remove` | Removes the app for the main user, data and all (`pm uninstall --user 0`); a preinstalled app stays on the phone to restore. Only with `mirror.apps.all` | Yes |
  | `remove_keep_data` | The same, keeping the app's data (`pm uninstall -k --user 0`): installing the app again (or restoring a preinstalled one) brings it back as it was. Only with `mirror.apps.all` | Yes |
  | `restore` | Puts back a preinstalled app removed for the main user (`cmd package install-existing --user 0`). Only with `mirror.apps.all` | Yes |

  The switch is **Manage apps from this PC**, in the phone's settings for
  that PC, off by default. The phone answers `ok` once Android confirms the
  change, which the PC waits up to 20 seconds for. Errors: `DENIED`
  (`mirroring` is off for the PC), `UNSUPPORTED` (no `mirror.apps.manage`,
  an action the phone doesn't know, or `remove`, `remove_keep_data` or
  `restore` without `mirror.apps.all`), `BAD_MESSAGE` (`pkg` isn't a package
  name), `APP_PROTECTED` (an app the phone and NectarLink need; see below),
  `APP_MANAGE_OFF` (the switch is off for this PC) and `INTERNAL` (Android
  refused or the command failed). A phone answers `APP_PROTECTED` before
  `APP_MANAGE_OFF`, since turning the switch on wouldn't help.

Some apps are never stopped, cleared, turned off or removed: Android itself, System
UI, Settings, the shell (Elevated runs as it), the phone app, the settings
storage, the permission controller, WebView, the package installer,
NectarLink, and, as the phone reads them for each request, the home screen,
keyboard, SMS and phone apps in use. `info` opens for any app, since it
changes nothing, and `restore` works for any, since it only puts back what
Android shipped.

A PC offers **Uninstall** (`mirror.apps.uninstall`) only for apps that
didn't come with the phone: for a preinstalled app Android would only take
its updates away. Those get `remove` instead. The phone removes the app for its
main user only: a clone or a work copy stays, with its data. It refuses a
preinstalled app.

On Android, the Elevated helper runs each request on a connection of its own
as one fixed command for user 0, never as a general shell command, and checks
the package name and the protected list again before it runs.

## 7. Latency over completeness

The stream is reliable, so a slow network would otherwise build up delay.
Instead, the phone keeps only a few packets waiting to go out: when that's
full it drops the picture and every one after it until a keyframe, and asks
its encoder for one. The PC likewise decodes everything it gets but shows
only the newest picture when it's behind, and asks for a keyframe when a
picture doesn't decode.

That queue fills only once QUIC stops taking data, and QUIC takes many
seconds of video on a slow link. So with `mirror.pace` (§3) the phone also
stops writing when it gets too far ahead of the PC's reports, until all that's
on its way has arrived; that wait also measures what the link carries, which
sets the encoder's bitrate. A frame with a keyframe queued behind it is
skipped.

Sound works the same way without keyframes: a packet that doesn't fit is
dropped on its own. The PC plays from a short buffer (about 40 ms),
plays silence and refills it when the network stalls, and drops the oldest
sound when more than 200 ms piles up, so sound stays in step with the
picture.

## 8. Privacy

The screen and sound are never recorded or logged by either side. Android shows that
the screen is being shared (in the status bar), and the user can stop it
there, from the phone's notification, or from the PC.

The phone's app list goes only to a PC that asks for it, with `mirroring`
on. Turned-off apps, and the full list (`all`), go only to a PC that may
look after them (§6.1), only when it asks, and the PC never saves them. Neither side logs package names
for `mirror.apps.manage`, only the action, the answer and how many apps were
listed.

## 9. One PC's screen on another PC

A PC asks another PC for its screen with the same messages as a phone asks a
PC: `mirror.start` for `session` 0, `mirror.displays`, `mirror.keyframe`,
`mirror.stop`, and the streams of §3 and §5. What differs:

- **Asked only of a PC that offers `mirror.capture.pc`**, which it does as soon
  as it can capture its screen, allowed or not. (`mirror.capture` only appears
  once some device may see it, too late for a first question.) An older PC is
  never asked. `audio` needs no `mirror.capture.sound` between two PCs. `app`,
  `watch`, `window`, `camera` and `sound_only` aren't used. A PC gets no
  `mirror.windows`, and no previews with `mirror.displays`: what it sees of the
  screen comes in its window only.
- **Its own permission**: the `pc_screen` toggle, off by default. `pc_mirror`,
  the phones' one, never counts for a PC, and `pc_screen` never for a phone.
- **The question is answered later.** A PC that may not see it yet gets the
  error `ASKING` at once, while the other PC asks its user. A yes starts the
  video stream as if it had just been asked; the viewer keeps its window
  waiting. A no, or nobody there, is `mirror.notice` with code `pc_refused` for
  session 0. The viewer may give up before that with `mirror.stop`, which takes
  the question away. "Allow once" lasts until the view stops.
- **One way at a time.** A PC that shows another PC's screen, or waits for it,
  answers that PC's `mirror.start` with the error `VIEWS_YOU`. Otherwise each
  would show the other inside itself, and `mirror.stop`, which names only
  session 0, would end both. The viewer notes that it's looking before it
  sends, so two PCs that ask each other at the same moment both hear it and
  neither starts.

```
error VIEWS_YOU | ASKING    re = n
t = "mirror.notice"         b = { code: "pc_refused" }
```

### 9.1 The mouse and keyboard

```
t = "mirror.mouse"   b = { x: float32, y: float32, ? buttons: uint8, ? dx: float32, ? dy: float32 }
```

- `mirror.mouse` (viewer → PC shown), not answered: the mouse on the screen
  shown. Always the whole mouse, never a change: `x`, `y` are fractions of the
  screen (0 to 1), `buttons` every button held (1 left, 2 right, 4 middle, 8
  back, 16 forward), and `dx`, `dy` the notches the wheel turned since the last
  message (positive: right, down; at most 100). The receiver moves its pointer
  first, then presses or lets go of what changed, then scrolls. If it can't
  move the pointer there, it only lets go. Back and
  forward are Alt+Left and Alt+Right. Anything out of range is dropped.
- Keys go as `remote.input` `key`, `text` and `press`
  ([remote.md](remote.md) §3.4), as from a PC beside this one.
- Both need the `remote_input` toggle for the viewer, or a yes for this view
  only, and a view that's on. A `mirror.mouse` without either is dropped, and
  the PC asks its user once, as for any other input. Every button is let go
  when the view ends, control is turned off or the link drops. An app that
  doesn't take it yet (NectarLink 0.1.8) drops every one and asks nobody, and
  `mirror.input` and `mirror.pen` from a PC are always dropped.
- Only between two PCs: a PC drops it from a phone.

### 9.2 As a monitor

A PC can show another PC's screen as one more monitor of it: full screen, on
one of its own monitors. It says so with `monitor` in `mirror.start`, the
size of that monitor in its own pixels (each side 320 to 16384):

- Sent only to a PC that offers `mirror.monitor`. An older one is asked
  without it, and shows its screen as in the rest of this section, at most
  2560 pixels on the longer side.
- **Pixel for pixel.** With `monitor`, the picture may be up to 3840 pixels on
  its longer side instead of 2560, still at most `max_size`. A screen within
  that is never scaled; the stream's config says the size. The PC sends less
  (2560) when only its processor could encode it.
- **A screen of its own.** On Windows `display` picks one of the monitors
  Windows has, which can be one that a virtual display driver makes. On Linux
  with Wayland, the system's sharing dialog also offers a new virtual screen,
  where the desktop has them (portal source type 4: GNOME, KDE Plasma). One
  made that way gets the size in `monitor` where the desktop lets the app
  choose (GNOME); it lasts as long as the view. On Wayland a view with
  `monitor` takes no input from the viewer: the PC's own mouse moves onto
  that screen.
- **Locked.** The viewer shows nothing of the picture from `pc_locked` until
  `pc_desktop_back`, rather than the last one dimmed. A PC on Linux sends both
  for a view with `monitor`, going by what logind says of its session.
- **The screen that was chosen, or none.** A viewer that remembers which screen was
  its monitor asks for that one by its `display` ID, once `mirror.displays` says
  that it's there. It never shows another in its place: it waits, or has its
  user pick, also when the screen goes away during the view (`pc_capture_failed`,
  and a list without it; with no list, as
  after a yes given once, the view ends). A PC lists its screens only to one that may see them
  now, and offers `mirror.displays` only while it shares or a switch for it is on
  for any device; no offer means the same as `DENIED`. After a yes the viewer
  asks for the list, and shows no picture until the `display` in the stream's
  config is the chosen one. A viewer that comes back by itself without a list
  asks by the ID from before the loss, or not at all. On Linux the PC's user picks
  in the system's dialog instead.
- **A monitor nobody looks at.** A PC on Windows can take a virtual monitor off its
  desktop once no view of its screen has been open for a while (30 seconds), if it was
  last shown with `monitor`. `mirror.displays` goes on listing it, with the size it had,
  `virtual` and no `preview`, and `mirror.start` with its `display` ID puts it back first,
  so the answer can take a few seconds longer. It keeps that ID when it's back, in the
  list and in the stream's config, until the PC's app ends. While the PC is locked it
  can't be put back, and isn't listed.
- **Back after a lost connection.** A viewer whose connection was lost, with
  neither side having stopped the view, asks again by itself once the PC is
  there, with `no_prompt`. The PC then never asks its user: where it would have
  to, it answers `DENIED`, and the viewer waits for its own user. The same on
  Linux where the system's sharing dialog would open, as far as the PC can tell:
  a desktop that no longer takes the choice it kept asks once more. `no_prompt`
  goes only to a PC that offers `mirror.monitor`; an older one would ask all the
  same.
- **Stopped stays stopped.** When the PC's user stops the view, the viewer may not
  hear of it, its connection being gone. The PC then answers `no_prompt` with the
  error `STOPPED`, whatever it allows, until the viewer asks without it or the
  PC's app ends.
- **One viewer at a time.** When the PC's screen, a player or its webcam goes to another
  device, it tells a viewer with `monitor` so with `mirror.notice` code `pc_in_use` for
  session 0, and ends that view. It's not a stop: the viewer waits, and asks again every
  few seconds with `no_prompt`. The PC answers the error `IN_USE` as long as the other
  device looks, and for 15 seconds after, as a phone that turns starts its view anew. So a
  viewer never takes the screen back by itself; only `mirror.start` without `no_prompt`
  does. The viewer also asks with `no_prompt` when it changes something about a picture
  that shows (the size, the sound, another screen), as it may not have heard yet that the
  view is over. `IN_USE` is only for a viewer that may come back; any other gets `DENIED`.
  For "Allow once" it counts as a lost connection.
- **Stop sharing is for every PC.** When the PC's user stops sharing, whoever looked, no
  paired PC comes back by itself after that: also not one that waits, or that wasn't
  connected. Each gets `STOPPED` until someone there asks.
- **A phone that views a PC** has no `no_prompt`. After `mirror.stop` for session 0, `DENIED`,
  `STOPPED` or `IN_USE` it doesn't send `mirror.start` again until its user asks; after a
  lost connection it does by itself.
- A yes given for this once ("Allow once") outlives a lost connection for 2
  minutes, counted from the first loss by a clock that goes on during sleep, for
  that view only: the same paired PC, its `mirror.start` with `monitor`, in the
  same direction, and for seeing only (control ends with the connection). A
  connection that another one replaced counts as lost. It's gone at once when
  either side stops the view, when `pc_screen` or reconnecting is turned off for
  that PC, when the pairing ends, when this PC sleeps, when it's locked or
  another user is in front, also if that's over again since, when the PC can't
  show anything to it after all, and when the app ends: it's kept in memory only.
  A viewer that closes its window while the connection is gone can't say so;
  whoever is at it can open it again in what's left of the 2 minutes. Where the PC
  can't surely tell whether it's locked, there is no such time: on Linux that's any
  desktop but GNOME and KDE Plasma, whose lock screens logind knows of.

```
error STOPPED | IN_USE      re = n
t = "mirror.notice"         b = { code: "pc_in_use" }
```

- `mirror.start` again with another `monitor`, or without one, changes it, as
  for `display`. On Wayland, going from one to the other opens the sharing
  dialog again.

### 9.3 A phone or tablet as a monitor

A phone asks a PC to make it a monitor of its own with the same `monitor` in
`mirror.start`, for `session` 0: the size it wants, in its own shape, upright or
sideways. `display` stays out. What §9.2 says of two PCs doesn't count here
unless it's repeated.

- **Sent only to a PC that offers `mirror.monitor.phone`.** One that doesn't, such
  as every PC before this, would show a screen it has: the phone never asks it, and a
  PC that no longer offers it answers `UNSUPPORTED`, without a question to its user.
  Windows always offers it. Linux does with Wayland on GNOME, KDE Plasma and Hyprland.
  A Mac never does.
- **The same permission** as viewing the PC's screen: `pc_mirror`, or "Allow once".
  Touch, keys and the pen need `remote_input`, and land on that monitor.
- **A new screen or none.** The PC never shows one that its user has before them. With
  none to show it sends `mirror.notice` with code `pc_no_monitor` for session 0, which
  ends the view as `pc_capture_failed` does. The phone doesn't ask again by itself
  after that.
- **Windows** takes the first virtual monitor on the desktop that isn't the main one, or
  brings back one that it took off (§9.2, "A monitor nobody looks at"). It gets the
  driver's resolution nearest to the size asked for, its shape before its size, turned a
  quarter where that's nearer. Its own comes back when the view ends.
- **On Wayland** the PC asks the portal for a virtual source only (type 4), in one
  session with the remote control of its mouse and keyboard where that's allowed. GNOME
  gives it the size asked for. KDE Plasma, from 6.5 on, gives it 1920 × 1080 in such a
  session. An older one would share the PC's real screens instead, so it's asked for the
  screen alone: its dialog sets the size, and touch does nothing there. A source that
  isn't virtual is turned down with `pc_no_monitor`.
- **On Hyprland** the PC has Hyprland itself make the monitor, in the size asked for, and
  asks the portal for a monitor. The one chosen has to be that one: by the name the
  portal says (`mapping_id`, from xdg-desktop-portal-hyprland 1.4.0 on), or by its size,
  which no other monitor there has. Any other is turned down the same way.
- **The stylus** goes as touches (`mirror.input`) to a PC on Linux, where the desktop
  chooses the screen of a pen tablet. That PC drops `mirror.pen` for such a view.
- **Turned, or another size:** `mirror.start` again with another `monitor`. On Wayland the
  screen stays and changes its size where the desktop lets it.
- **Lost connection:** as for any view of a phone. It asks again by itself once the PC is
  back, and the PC asks its user if only "Allow once" was given.
- **Another device** that looks at the PC takes it over, as with any view of a phone. The
  phone gets no `pc_in_use`, and doesn't come back by itself.

```
t = "mirror.notice"         b = { code: "pc_no_monitor" }
```

## 10. One phone's screen on another phone or tablet

A phone or tablet asks another one for its screen (#1775). Its user answers
each time; no toggle, capability or earlier answer stands in for that.

Between two phones every `mirror.*` and `pointer.*` message and the `mirror`
service are refused with `DENIED`, but for these:

| Message | Let in |
|---|---|
| `mirror.start` | Always: it's the question |
| `mirror.stop` | While that phone asks here, sees this screen, or shows its own here |
| `mirror.input`, `mirror.keyframe` | Once the picture is on its way to that phone |
| `mirror.notice` | From the phone that was asked |
| the `video` stream | One, from the phone that was asked. Never `audio` |

- **Asked only of a phone that offers `mirror.capture.phone`**, by one that
  offers `mirror.view.phone`; each checks the other. `mirror.capture` and
  `mirror.view` don't count here. A phone that offers neither isn't sent
  anything.
- `mirror.start` asks for `session` 0 with `max_size` (at most 1920), `fps` (at
  most 60) and `bitrate`, and nothing else: with sound, an app, a power setting
  or any other option it's `BAD_MESSAGE`.
- The phone answers with an error in every case. `ASKING`: its user is being
  asked; the video stream follows a yes. Otherwise nobody was asked:

| Error | Why |
|---|---|
| `DENIED` | Its `phone_screen` toggle is off for that device. On by default: it allows the question, never the view |
| `PHONE_LOCKED` | It's locked, or its screen is off |
| `NOT_LOCAL` | The two aren't on one network or a cable. A relay, a tailnet, the internet and Bluetooth don't count, by the rule for unlocking a PC ([unlock.md](unlock.md)) |
| `VIEWS_YOU` | It sees, or asked for, the screen of the phone that asks |
| `BUSY` | It shows its screen to another device, or sees another one's |
| `ASK_LATER` | A pause runs |
| `CANT_ASK` | It can't put a question up, or couldn't say who sees its screen: notifications are off, or the one that says so is silent |
| `UNSUPPORTED` | One of the two capabilities is missing |

- **The question** waits a minute, and Android's own question another minute
  after the yes. The capture is always Android's (MediaProjection), at every
  power level. Until the picture is on its way, everything the asking device
  sends to use this phone is dropped, its touchpad (`remote.input`) included.
- **A pause after each no:** 1 minute, then 5, then 30 for each further one. No
  answer counts as a no, and so does every third question in a row that the
  other side took back, that a lost connection ended or that locking the phone
  did. A yes starts the count over. **Stop** on the phone counts as a no too.
- **It's over** when either side says so, and by itself when the phone is
  locked, its screen goes off or another of its users has it, when it can't say
  who sees its screen any more, when only the viewer touched it for as long as
  its screen stays on, after 30 minutes, when the link isn't local any more, and
  when the connection it was allowed on ends. The phone checks this twice a
  second, and does nothing to stay awake.
  Coming back means asking again. The phone sends `mirror.notice` for session 0
  with why:

```
phone_refused | phone_no_answer | phone_locked | phone_stopped
             | phone_time_up | phone_not_local | phone_capture_failed
```

  The viewer leaves with `mirror.stop`.
- **One at a time.** A phone shows its screen to one device, or sees one, never
  both. While it shows its screen to a phone, a PC's `mirror.start` for the
  screen is `BUSY`. A question nobody has answered yet keeps no PC out; if the
  PC's mirroring has started by then, a yes to the question ends in
  `phone_capture_failed`.
- `mirror.input` takes `touch`, `text`, and the keys `back`, `home`, `recents`,
  `enter`, `backspace`, `delete`, `left`, `right`, `up`, `down` and `tab`. At
  most 800 a second; the viewer merges a finger's moves. A finger other than the
  first needs `mirror.touch.multi`, as from a PC.
- Whether the phone takes `mirror.input` at all is what its question said, for
  the whole view. It isn't applied on NectarLink's own screens, in Android's
  Settings, in app stores, nor where Android installs an app or gives one a
  permission; `back`, `home` and `recents` are. While a phone's screen is shown,
  `remote.input` does nothing there, whichever device sends it.
