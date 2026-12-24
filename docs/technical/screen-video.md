# Screen video implementation

Windows uses Media Foundation for screen encoding and video decoding. It checks
each adapter's decoder profile and enumerates screen encoders for that adapter's
LUID. Screen mirroring and the webcam share decoder selection; webcam textures
retain their producer's adapter LUID when passed to the virtual camera.

When decoding switches devices, the receiver requests a keyframe before
resuming.

For Second screen (the PC's screen on a phone), the PC captures the monitor
chosen with `mirror.displays`/`options.display` through DXGI Desktop Duplication,
encodes with the same Media Foundation path, and picks the first encoder that
answers; when that candidate fails with `E_UNEXPECTED` (common when a virtual
display adapter is enumerated first), the production path calls `next_encoder`
and falls through to the next candidate. The phone is the viewer and asks for a
keyframe when its decoder restarts, as in phone-to-PC mirroring.

Linux tries FFmpeg's NVENC, VAAPI and QSV hardware encoders, with OpenH264 as
the final H.264 fallback. It tries available CUDA devices and DRM render nodes
for hardware decoding before falling back to software. Decoded pictures are
downloaded as NV12 for the Qt renderer. Linux advertises `mirror.decode.hevc`
when its hardware HEVC decoder initializes.

## Extended display (Windows)

Second screen's Extend mode uses MikeTheTech's Virtual Display Driver (MttVDD),
a separate MIT-licensed kernel driver. NectarLink does not ship or install it
without the user's explicit consent: the page explains the driver, opens its
official signed release page, and waits for the user to install it.

The app talks to the installed driver through
`\\.\pipe\MTTVirtualDisplayPipe`, one UTF-16 command per connection:
`PING` answers `PONG`, and `SETDISPLAYCOUNT <n>` rewrites the count in
`vdd_settings.xml`. Only `<count>` and `<resolutions>` are edited; the user's
`<gpu>`, `<options>` and comments are preserved. The virtual monitor is sized
from the phone's last known view, up to 3840 pixels on its long edge, at the
chosen orientation and frame rate (60 Hz by default, 120 Hz when the settings
file lists it).

Because some driver versions reinitialize the adapter without re-reading the
count, the app verifies that the monitor actually appeared in the Windows
display list and reports a visible error (`monitor_not_found`,
`virtual_display_failed`) instead of streaming a missing display. A marker file
records whether the monitor was created by NectarLink, so a crash's orphan is
removed at the next start and a monitor the user chose to keep is left alone.

Uninstall the Virtual Display Driver before a major GPU driver update. Leaving
it installed across such an update can produce a black screen.

License: `LICENSES/MttVDD-MIT.txt` (MIT, Copyright (c) 2024 Virtual Display).
