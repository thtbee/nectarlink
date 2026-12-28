# Phone wallpaper (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A PC can draw the phone's own home-screen wallpaper on the phone picture on
its Home, when its user chose **Phone's wallpaper** in **Settings ›
Appearance › Phone picture**. The PC asks; the phone sends a small JPEG
right away and again whenever its wallpaper changes, for as long as that
session lasts. It goes only to a paired PC over the encrypted connection.

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `wallpaper.send` | phone | Answers `wallpaper.watch` and sends `wallpaper.image` (0.1.7 and later) |

A phone offers it whether or not it can read its wallpaper right now:
`wallpaper.image` says why when it can't. A PC sends `wallpaper.watch` only
to a phone that offers it. An older phone offers nothing, and the PC keeps
its own look and says the phone needs NectarLink 0.1.7.

## 2. Messages

```
t = "wallpaper.watch"   id   b = { on: bool }                    PC to phone, request
t = "ok"                re                                       its reply
t = "wallpaper.image"        b = { jpeg?: bytes, why?: text }    phone to PC, one way
```

Both go on the control stream. Neither goes over Bluetooth, which carries
only small messages.

### 2.1 `wallpaper.watch` (PC to phone)

`on: true` asks for the wallpaper now and after every change, until the
session ends or the PC sends `on: false`. The phone replies `ok`, then sends
`wallpaper.image`. A phone that doesn't send its wallpaper replies
`unsupported`. A missing body reads as `on: false`.

The phone forgets who asked when the session ends, so the PC asks again on
each connection while its choice is **Phone's wallpaper**. When its user
makes another choice, the PC sends `on: false` and deletes what it kept.

### 2.2 `wallpaper.image` (phone to PC)

Either a picture or a reason, never both:

- `jpeg`: the home-screen wallpaper as a baseline or progressive JPEG, cut
  from its middle to the phone screen's shape and scaled to fit 360 by 780
  pixels, at most 80 KiB (81,920 bytes). The phone lowers the quality until
  it fits, and sends a reason instead if it never does.
- `why`, with no picture:
  - `live`: a live wallpaper, or one the phone's maker draws itself. It has no picture, so the PC keeps its own look.
  - `access`: the phone needs a permission its user can give. On Android 13
    and later only an app with All files access may read the wallpaper; before
    Android 13 the photos permission is enough.
  - `store`: this build of the phone app can't read it. The Google Play build
    never has All files access, so on Android 13 and later it says this.
  - `off`: the phone's user turned off Photos for this PC.
  - `none`: it couldn't be read for another reason.

A PC treats a reason it doesn't know as `none`, and drops a picture that
isn't a JPEG (it must start `FF D8 FF`) or is over 80 KiB. It drops a
`wallpaper.image` it didn't ask for. Receivers skip fields they don't know.

## 3. Switches

Both sides go by their `photos` device toggle for the other, since a
wallpaper is a picture from the phone:

- A phone with Photos off for a PC sends `why: "off"` instead of the picture,
  and the picture again when it's turned back on.
- A PC with Photos off for a phone doesn't ask, sends `on: false` if it had,
  and deletes what it kept.

The phone reads its wallpaper only while a PC watches it, and once per
change however many PCs watch.

## 4. On the PC

The PC keeps the last picture each phone sent in its data folder
(`cache/wallpapers`), so it still shows while the phone is offline. It
deletes a phone's picture when the phone sends a reason instead, when the
phone is unpaired, when Photos for it is turned off, and all of them when
another choice is made.
