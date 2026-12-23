# Elevated over USB

> Status: draft (v0). Part of [the protocol](v0.md). Breaking changes are
> allowed until v1. License: CC BY 4.0.

Elevated runs a small helper on the phone as Android's shell user
(`app_process`, from the app's own APK). The phone normally starts it through
its own wireless debugging. A phone plugged into a PC with USB debugging
allowed — or reached by that PC over wireless `adb connect` while keeping its
session on Wi-Fi — can instead ask that PC to start it, the way scrcpy starts
its server.

## 1. Capability

| Capability | Offered by | Meaning |
|---|---|---|
| `elevated.usb` | PC | Can start an adb-connected phone's helper over adb |

A PC offers it while it watches adb for phones.

## 2. Messages

```
t = "elevated.usb.start"   id = n   b = { apk: text, token: text, grants: [text] }
t = "elevated.usb.ready"   id = n   b = { port: uint }
```

The phone sends `elevated.usb.start`. The PC:

1. Refuses unless the request is valid (§3) and the phone is connected to it
   over USB (through that phone's own adb serial) or over wireless adb after
   `app.nectarlink.adbprobe` confirms that serial is the requesting phone.
2. Runs each grant in the phone's shell, waiting up to 10 seconds for each.
3. Runs `CLASSPATH=<apk> app_process /system/bin
   app.nectarlink.android.elevated.InputServer <token>` and waits up to 15
   seconds for its first line, `ready <port>`.
4. Answers `elevated.usb.ready` with that port, or an error.

The phone asks only PCs that offer this, one after another, the one on its cable
first, each with a new token.

The phone connects to the helper on its own loopback address and that port, and
the two check each other with the token, as when it starts the helper itself. The helper runs while the PC holds its adb shell:
until the phone asks again, the adb connection ends, or the PC's node stops.

## 3. What the PC accepts

The PC runs nothing but the app's own helper and grants, and only words the
shell reads as single words (letters, digits and `._/=~+-:`):

- `apk`: the app's own installed APK, `/data/app/<package>-<random>/base.apk` or
  `/data/app/~~<random>/<package>-<random>/base.apk`, where `<package>` (the
  folder's name up to its first `-`) **MUST** be exactly `app.nectarlink`. A path
  that only contains that name can be another app's, whose code would then run as
  the shell. Letters, digits and `._/=~+-` only, without `..` or `:` (`CLASSPATH`
  splits at it), at most 512 bytes.
- `token`: 32 to 64 hexadecimal characters.
- `grants`: at most 8, each one of:
  - `pm grant app.nectarlink android.permission.<NAME>`
  - `appops set app.nectarlink <OP> allow` (`OP` in capitals and `_`)
  - `cmd notification allow_dnd app.nectarlink`
  - `cmd notification allow_listener app.nectarlink/<component>`

## 4. A PC shows its debugging access

A PC the phone's debugging lets in can already tap, type and change anything on
it (`adb shell`). The phone uses that to decide what else it takes from that PC:
taps on NectarLink's own screens ([mirroring](mirror.md) §4), which matter on a
phone whose own screen is broken.

| Capability | Offered by | Meaning |
|---|---|---|
| `adb.proof` | PC | Shows a phone that it has debugging access to it, when asked |

```
t = "adb.prove"   id = n   b = { nonce: text }
t = "ok"          re = n
```

1. While USB debugging is on with a cable in, or wireless debugging is on, the
   phone sends `adb.prove` to a paired PC with a new random `nonce`, 32 lowercase
   hexadecimal characters. It goes over the PC's own session, so no other
   device sees it.
2. The PC looks for the phone among the devices its adb lists as `device`, over
   USB or wireless, and runs in its shell what it runs before a USB tunnel
   ([v0](v0.md) §9.3): `content query --uri
   content://app.nectarlink.adbprobe/usb/<PC's device ID>/<nonce>`. It checks
   that NectarLink owns that provider and that the answer names this phone.
3. The provider keeps the nonce for the PC the URI names, only when the caller's
   UID is the shell's or root's. Android runs a computer's commands as the shell
   only after it accepted that computer's debugging key.
4. The PC answers `ok`, or `UNSUPPORTED` when its adb doesn't reach the phone.

The phone **MUST** go only by the nonce: it has to be there, kept for the ID of
the PC it asked, each used once. The PC's answer proves nothing. A phone **MUST
NOT** take a proof as lasting, since it can't see its user revoke a debugging
key: this implementation counts one for 3 minutes, asks again after 2 while the
PC goes on, and drops them all when the cable comes out or debugging is turned
on or off.

What it shows is that this PC, now, can have commands run in the phone's shell,
itself or through something that hands them on for it: another computer the
phone's debugging lets in, or an app on the phone the user gave the shell to
(Shizuku, an app paired to wireless debugging). NectarLink's own Elevated helper
isn't one: it runs only its listed commands, and this isn't among them.
