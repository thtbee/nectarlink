# Niri and Noctalia (Linux)

NectarLink runs on [Niri](https://github.com/YaLTeR/niri), the scrolling Wayland compositor, and works with the [Noctalia](https://github.com/noctalia-dev/noctalia-shell) desktop shell through a community plugin. Most of what's here came from [@vladikchi](https://github.com/vladikchi), who tracked down what Niri needed and wrote the plugin ([Discussion #511](https://github.com/thtbee/nectarlink/discussions/511)).

NectarLink knows it's on Niri when `NIRI_SOCKET` is set, as Niri does for the apps it starts. The Niri-only behavior below applies only then; other desktops are unchanged.

## What works on Niri

- **Typing from the phone** uses the keyboard layout that's active in Niri right now. NectarLink asks Niri for it (`niri msg -j keyboard-layouts`) and matches it to the installed XKB layouts, so switching layouts while you type works. If Niri can't say, or the layout isn't one XKB knows, NectarLink doesn't guess: characters it can't place on a key aren't typed.
- **Nectar Island** hides as soon as it has nothing to show. On other Wayland desktops it stays up, empty, for a few minutes so a spot you dragged it to is kept, but on Niri an empty window still catches clicks. Niri decides where a window opens, so the Island can come back somewhere else; a window rule keeps it in one place (see below).
- **Sharing the PC's screen with the phone** goes through the desktop portal and PipeWire, as on other Wayland desktops. When the regular capture gets no frames for 3 seconds, which happens with some NVIDIA setups, NectarLink switches to OpenGL capture and keeps using it.
- Everything else (files, clipboard, notifications, calls, mirroring the phone, the webcam) works as on any other Wayland desktop.

## Setting up Niri

1. **Screen sharing** needs Niri's portal for screencasts, `xdg-desktop-portal-gnome`, running, and GStreamer's PipeWire capture: `gst-launch-1.0` and `pipewiresrc` (`gstreamer1.0-tools` and `gstreamer1.0-pipewire` on Debian and Ubuntu). The OpenGL capture also needs GStreamer's GL elements (`glupload`, `glcolorconvert`, `gldownload`), which come with `gst-plugins-base` (`gstreamer1.0-gl` on Debian and Ubuntu).
2. **To keep Nectar Island in one place**, add a window rule to Niri's `config.kdl`. This one puts it at the top center of the screen:

   ```kdl
   window-rule {
       match app-id="^nectarlink$" title="^Nectar Island"
       open-floating true
       default-floating-position x=0 y=8 relative-to="top"
   }
   ```

   The Island's title follows NectarLink's language. If yours isn't in English, run `niri msg windows` while the Island shows and use the title it lists.

## Noctalia

[NectarLink for Noctalia](https://noctalia.dev/plugins/community/nectarlink) is a community plugin by @vladikchi, in Noctalia's own plugin store. It puts your phone's battery in the Noctalia bar, and opens a panel with the phone's notifications, Messages, Calls, Photos and Apps, your Deck, its switches (Do Not Disturb, ringer, flashlight, Wi-Fi, Bluetooth, hotspot), ringing it, and starting screen mirroring, the webcam, the phone's sound, sending the PC's sound and typing on it. It's not made by NectarLink: questions and problems with the plugin go to [Noctalia's community plugins](https://github.com/noctalia-dev/community-plugins/tree/main/nectarlink).

From NectarLink 0.1.7, the plugin works with NectarLink as it comes; it talks to the app through the [local API](../api.md) (level 2).

To set it up:

1. In NectarLink, turn on **Local automation API** in **Settings › Connection**.
2. For the phone's notifications, messages, call history and photos in the panel, turn on **Notifications and messages** right below it. Apps you hide in NectarLink stay hidden in the panel too.
3. In Noctalia, open **Settings › Plugins › Plugin Store**, turn on **NectarLink** from the **community** source, and add its widget to your bar.
4. Run NectarLink and Noctalia as the same user, with NectarLink's usual data folder: the plugin reads the API's key from `~/.local/share/Nectarlink/api-token.json`.
5. If Noctalia runs with an HTTP proxy set, add `127.0.0.1` to `no_proxy`. The plugin won't send NectarLink's key through a proxy.

Actions in the panel do what the app's own buttons do, and the phone may still ask first: sharing its screen, for example. Turning off the phone's Wi-Fi can cut it off from the PC; NectarLink does it only when the plugin says you confirmed.
