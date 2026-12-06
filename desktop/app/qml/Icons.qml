// SPDX-License-Identifier: GPL-3.0-or-later
// Generated from docs/design/icons.json by `cargo xtask icons`. Do not edit.
pragma Singleton
import QtQuick

// The app's icons. Glyphs are Material Symbols Rounded code points, each a
// one-character string, for Icon's `name`; the marks are filled outlines on
// a 24×24 grid for PathIcon.
QtObject {
    // The bundled icon font (assets/icons), renamed so an installed copy of
    // Material Symbols can't stand in for it.
    readonly property string fontFamily: "Material Symbols Rounded NL"
    // Glyphs that point one way: Icon flips them in right-to-left layouts.
    readonly property var mirrored: ({ "\ue0b2": true, "\ue0b4": true, "\ue0b5": true, "\ue14a": true, "\ue15a": true, "\ue163": true, "\ue166": true, "\ue241": true, "\ue5cb": true, "\ue5cc": true, "\ue89e": true })
    // The stroke drawings the glyphs had before Material Symbols, SVG paths on
    // a 24×24 grid (round caps and joins), by glyph: Icon draws these instead.
    // Glyphs added since have none and are drawn as glyphs.
    readonly property var strokes: ({
        "\ue02b": "M12 19v3M15 9.34V5a3 3 0 0 0-5.68-1.33M16.95 16.95A7 7 0 0 1 5 12v-2M18.89 13.23A7 7 0 0 0 19 12v-2M2 2l20 20M9 9v3a3 3 0 0 0 5.12 2.12", // micOff
        "\ue034": "M6 4h3a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM15 4h3a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1z", // pause
        "\ue037": "M6 5a2 2 0 0 1 3.01-1.73l11 6.99a2 2 0 0 1 0 3.48l-11 7A2 2 0 0 1 6 19z", // play
        "\ue044": "M6.03 4.29A2 2 0 0 0 3 6v12a2 2 0 0 0 3.03 1.72l10-6a2 2 0 0 0 0-3.44zM20 5v14", // skipNext
        "\ue045": "M17.97 4.29A2 2 0 0 1 21 6v12a2 2 0 0 1-3.03 1.72l-10-6a2 2 0 0 1 0-3.44zM4 5v14", // skipPrevious
        "\ue047": "M7.5 6h9A1.5 1.5 0 0 1 18 7.5v9a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 16.5v-9A1.5 1.5 0 0 1 7.5 6z", // stopSquare
        "\ue04b": "M4 6h10a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM16 10.5l5.25-3.06a.5.5 0 0 1 .75.43v8.26a.5.5 0 0 1-.75.43L16 13.5", // video
        "\ue04d": "M11 4.7a.7.7 0 0 0-1.2-.5L6.4 7.6A1.4 1.4 0 0 1 5.4 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.4a1.4 1.4 0 0 1 1 .4l3.4 3.4a.7.7 0 0 0 1.2-.5zM16 9a5 5 0 0 1 0 6", // volumeDown
        "\ue04f": "M11 4.7a.7.7 0 0 0-1.2-.5L6.4 7.6A1.4 1.4 0 0 1 5.4 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.4a1.4 1.4 0 0 1 1 .4l3.4 3.4a.7.7 0 0 0 1.2-.5zM16.5 9.5l5 5M21.5 9.5l-5 5", // soundOff
        "\ue050": "M11 4.7a.7.7 0 0 0-1.2-.5L6.4 7.6A1.4 1.4 0 0 1 5.4 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.4a1.4 1.4 0 0 1 1 .4l3.4 3.4a.7.7 0 0 0 1.2-.5zM16 9a5 5 0 0 1 0 6M19.36 18.36a9 9 0 0 0 0-12.72", // speaker, volumeUp
        "\ue056": "M21 12a9 9 0 1 1-9-9 9.75 9.75 0 0 1 6.74 2.74L21 8M21 3v5h-5", // forward10
        "\ue059": "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5", // rewind10
        "\ue061": "M12 6a6 6 0 1 0 0 12 6 6 0 0 0 0-12z", // record
        "\ue069": "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM2 8h20M6 4v4M10 4v4", // window
        "\ue0b2": "M7 17L17 7M9 7h8v8", // callOutgoing
        "\ue0b4": "M3 8l6 6 5-5 7 7M3 14V8h6", // callMissed
        "\ue0b5": "M17 7L7 17M7 9v8h8", // callIncoming
        "\ue0bc": "M5.2 4.5a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M11.2 4.5a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M17.2 4.5a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M5.2 10a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M11.2 10a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M17.2 10a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M5.2 15.5a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M11.2 15.5a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M17.2 15.5a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0M11.2 20.5a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0", // dialpad
        "\ue0c9": "M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2zM8 8.5h8M8 12.5h5", // messages
        "\ue145": "M12 5v14M5 12h14", // plus
        "\ue14a": "M10 5a2 2 0 0 0-1.34.52l-6.33 5.74a1 1 0 0 0 0 1.48l6.33 5.74A2 2 0 0 0 10 19h10a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2zM12 9l6 6M18 9l-6 6", // backspace
        "\ue14d": "M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2zM4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2", // copy
        "\ue14f": "M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2", // clipboard
        "\ue149": "M21 8v13H3V8M1 3h22v5H1zM10 12h4", // archive
        "\ue159": "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM22 6l-10 7L2 6", // mail
        "\ue163": "M14.54 21.69a.5.5 0 0 0 .94-.02l6.5-19a.5.5 0 0 0-.64-.64l-19 6.5a.5.5 0 0 0-.02.94l7.93 3.18a2 2 0 0 1 1.11 1.11zM21.85 2.15L10.91 13.09", // send
        "\ue16f": "M18.84 12.25l1.72-1.71a5 5 0 0 0-7.07-7.07l-1.72 1.71M5.17 11.75l-1.71 1.71a5 5 0 0 0 7.07 7.07l1.71-1.71M8 2v3M2 8h3M16 19v3M19 16h3", // unlink
        "\ue1a5": "M4 6h12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM21.5 10v4", // battery
        "\ue1a7": "M7 7l10 10-5 5V2l5 5L7 17", // bluetooth
        "\ue1e0": "M10 3v4M14 3v4M7 7h10v5a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2zM12 14v7", // usb
        "\ue201": "M7.5 2h9A2.5 2.5 0 0 1 19 4.5V13M19 17v2.5a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 5 19.5V5M10 18.5h4M2 2l20 20", // screenOff
        "\ue202": "M4.5 19v-2M9.5 19v-6M14.5 19v-10M19.5 19V5", // signal
        "\ue226": "M16 6l-8.41 8.59a2 2 0 0 0 2.83 2.83l8.41-8.59a4 4 0 1 0-5.66-5.66l-8.38 8.55a6 6 0 1 0 8.49 8.49l8.38-8.55", // attach
        "\ue241": "M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01", // listBullets
        "\ue262": "M4 7V4h16v3M12 4v16M9 20h6", // text
        "\ue2c7": "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2z", // folder
        "\ue30c": "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 21h8M12 17v4", // desktop
        "\ue312": "M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM6 9.5h1.5M10 9.5h1.5M14 9.5h1.5M17.5 9.5H19M7 14h10", // keyboard
        "\ue31d": "M12 2a3 3 0 0 1 3 3v7a3 3 0 0 1-6 0V5a3 3 0 0 1 3-3zM19 10v2a7 7 0 0 1-14 0v-2M12 19v3", // mic
        "\ue321": "M6 5h12a2 2 0 0 1 2 2v8.5a2 2 0 0 0 .21.9l1.07 2.15a1 1 0 0 1-.9 1.45H3.62a1 1 0 0 1-.9-1.45L3.79 16.4A2 2 0 0 0 4 15.5V7a2 2 0 0 1 2-2zM3.95 16h16.1", // laptop
        "\ue3a5": "M8 3h11a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM4 7v11a3 3 0 0 0 3 3h11", // glass
        "\ue3ab": "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41", // brightness
        "\ue3f4": "M4 5a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zM8.5 10a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3zM4 17l4.5-4.5a1.5 1.5 0 0 1 2.12 0L14 16l2.5-2.5a1.5 1.5 0 0 1 2.12 0L20 15", // photo
        "\ue405": "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z", // music
        "\ue40a": "M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8zM13 6.5a.6.6 0 1 0 1.2 0 .6.6 0 1 0-1.2 0M17 10.5a.6.6 0 1 0 1.2 0 .6.6 0 1 0-1.2 0M6 12.5a.6.6 0 1 0 1.2 0 .6.6 0 1 0-1.2 0M8 7.5a.6.6 0 1 0 1.2 0 .6.6 0 1 0-1.2 0", // palette
        "\ue412": "M14 4a2 2 0 0 1 1.76 1.05l.49.9A2 2 0 0 0 18 7h2a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2h2a2 2 0 0 0 1.76-1.05l.49-.9A2 2 0 0 1 10 4zM12 10a3 3 0 1 0 0 6 3 3 0 0 0 0-6z", // camera
        "\ue51c": "M20.99 12.49a9 9 0 1 1-9.47-9.47c.4-.02.62.46.4.8a6 6 0 0 0 8.27 8.27c.34-.22.82 0 .8.4z", // moon
        "\ue5c3": "M4.5 3h4A1.5 1.5 0 0 1 10 4.5v4A1.5 1.5 0 0 1 8.5 10h-4A1.5 1.5 0 0 1 3 8.5v-4A1.5 1.5 0 0 1 4.5 3zM15.5 3h4A1.5 1.5 0 0 1 21 4.5v4a1.5 1.5 0 0 1-1.5 1.5h-4A1.5 1.5 0 0 1 14 8.5v-4A1.5 1.5 0 0 1 15.5 3zM4.5 14h4a1.5 1.5 0 0 1 1.5 1.5v4A1.5 1.5 0 0 1 8.5 21h-4A1.5 1.5 0 0 1 3 19.5v-4A1.5 1.5 0 0 1 4.5 14zM15.5 14h4a1.5 1.5 0 0 1 1.5 1.5v4a1.5 1.5 0 0 1-1.5 1.5h-4a1.5 1.5 0 0 1-1.5-1.5v-4a1.5 1.5 0 0 1 1.5-1.5z", // apps
        "\ue5cb": "M15 18l-6-6 6-6", // back
        "\ue5cc": "M9 18l6-6-6-6", // chevronRight
        "\ue5cd": "M18 6L6 18M6 6l12 12", // close
        "\ue5ce": "M18 15l-6-6-6 6", // chevronUp
        "\ue5cf": "M6 9l6 6 6-6", // chevronDown
        "\ue5d3": "M5 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0M11 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0M17 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0", // more
        "\ue5d5": "M3 12a9 9 0 0 1 15-6.7L21 8M21 3v5h-5M21 12a9 9 0 0 1-15 6.7L3 16M3 21v-5h5", // refresh
        "\ue63e": "M2 8.82a15 15 0 0 1 20 0M5 12.86a10 10 0 0 1 14 0M8.5 16.43a5 5 0 0 1 7 0M11.5 19.8a.5.5 0 1 0 1 0 .5.5 0 1 0-1 0", // wifi
        "\ue65f": "M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z", // sparkle
        "\ue668": "M20 6L9 17l-5-5", // check
        "\ue798": "M12 3a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM8.5 9a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM15.5 9a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11z", // colorDrop
        "\ue7ba": "M7.5 2h9A2.5 2.5 0 0 1 19 4.5v15a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 5 19.5v-15A2.5 2.5 0 0 1 7.5 2zM10 18.5h4", // phone
        "\ue7f5": "M10.27 21a2 2 0 0 0 3.46 0M3.26 15.33A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.67C19.41 13.96 18 12.5 18 8A6 6 0 0 0 6 8c0 4.5-1.41 5.96-2.74 7.33z", // bell
        "\ue7f7": "M10.27 21a2 2 0 0 0 3.46 0M3.26 15.33A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.67C19.41 13.96 18 12.5 18 8A6 6 0 0 0 6 8c0 4.5-1.41 5.96-2.74 7.33zM4 2C2.8 3.7 2 5.7 2 8M20 2c1.2 1.7 2 3.7 2 6", // ring
        "\ue80d": "M18 8a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 22a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM8.59 13.51l6.83 3.98M15.41 6.51l-6.82 3.98", // share
        "\ue85d": "M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2M8.5 11h7M8.5 14.5h7M8.5 18h4.5", // clipboardList
        "\ue86f": "M16 18l6-6-6-6M8 6l-6 6 6 6", // code
        "\ue871": "M5 3h4a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM15 3h4a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM15 11h4a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-4a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2zM5 15h4a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-2a2 2 0 0 1 2-2z", // deck
        "\ue873": "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7zM14 2v4a2 2 0 0 0 2 2h4", // file
        "\ue87a": "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM16.24 7.76l-2.12 6.36-6.36 2.12 2.12-6.36 6.36-2.12z", // compass
        "\ue87e": "M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7z", // heart
        "\ue88e": "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 16v-4M11.6 8a.4.4 0 1 0 .8 0 .4.4 0 1 0-.8 0", // info
        "\ue899": "M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2zM7 11V7a5 5 0 0 1 10 0v4M12 15.5v2", // lock
        "\ue89e": "M15 3h6v6M10 14L21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6", // openExternal
        "\ue8b3": "M4 12a8 8 0 1 0 8-8 8.7 8.7 0 0 0-6 2.4L4 8.5M4 4v4.5h4.5M12 7.5v4.5l3.2 1.8", // history
        "\ue8b8": "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM9.67 4.14a2.34 2.34 0 0 1 4.66 0 2.34 2.34 0 0 0 3.32 1.91 2.34 2.34 0 0 1 2.33 4.03 2.34 2.34 0 0 0 0 3.84 2.34 2.34 0 0 1-2.33 4.03 2.34 2.34 0 0 0-3.32 1.91 2.34 2.34 0 0 1-4.66 0 2.34 2.34 0 0 0-3.32-1.91 2.34 2.34 0 0 1-2.33-4.03 2.34 2.34 0 0 0 0-3.84 2.34 2.34 0 0 1 2.33-4.03 2.34 2.34 0 0 0 3.32-1.91z", // settings
        "\ue8f5": "M10.73 5.08a10.74 10.74 0 0 1 11.2 6.57 1 1 0 0 1 0 .7 10.75 10.75 0 0 1-1.44 2.49M14.08 14.16a3 3 0 0 1-4.24-4.24M17.48 17.5a10.75 10.75 0 0 1-15.42-5.15 1 1 0 0 1 0-.7 10.75 10.75 0 0 1 4.45-5.14M2 2l20 20", // eyeOff
        "\ue92e": "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M10 11v6M14 11v6", // trash
        "\ue945": "M8 5a1 1 0 1 0 2 0 1 1 0 1 0-2 0M8 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0M8 19a1 1 0 1 0 2 0 1 1 0 1 0-2 0M14 5a1 1 0 1 0 2 0 1 1 0 1 0-2 0M14 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0M14 19a1 1 0 1 0 2 0 1 1 0 1 0-2 0", // grip
        "\ue997": "M12 3a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM8.5 9a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM15.5 9a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11z", // colorSwatch
        "\ue9b2": "M3 10a2 2 0 0 1 .71-1.53l7-6a2 2 0 0 1 2.58 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM9 21v-6a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v6", // home
        "\ue9de": "M9 11l3 3L22 4M21 12v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11", // checkSquare
        "\ue9e0": "M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10zM9 12l2 2 4-4", // shield
        "\ue9f5": "M7 7h10a5 5 0 0 1 0 10H7A5 5 0 0 1 7 7zM10 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z", // toggleOff
        "\ue9f6": "M7 7h10a5 5 0 0 1 0 10H7A5 5 0 0 1 7 7zM20 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z", // toggleOn
        "\uea07": "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM2 12h20M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20", // globe
        "\uea0b": "M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z", // bolt
        "\uea19": "M4 19.5A2.5 2.5 0 0 1 6.5 17H20M4 19.5A2.5 2.5 0 0 0 6.5 22H20V2H6.5A2.5 2.5 0 0 0 4 4.5v15zM8 7h8M8 11h6", // book
        "\ueb8e": "M4 17l6-6-6-6M12 19h8", // terminal
        "\uef49": "M3 10.2v3.6a1.2 1.2 0 0 0 1.2 1.2H7l8.6 4.6a.6.6 0 0 0 .9-.5V4.9a.6.6 0 0 0-.9-.5L7 9H4.2A1.2 1.2 0 0 0 3 10.2zM7 15l1.6 4.6M20 9.5a3.5 3.5 0 0 1 0 5", // megaphone, whatsNew
        "\uef6b": "M4 3h3a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM17 3h3a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM4 16h3a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1zM16 16h4v4h-4zM12 4v4M4 12h4M12 12h4M12 16v4M20 12h-1", // qr
        "\uef7a": "M11 3a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM21 21l-4.34-4.34", // search
        "\uefef": "M10 2v2M14 2v2M6 2v2M16 8a1 1 0 0 1 1 1v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1h14a4 4 0 1 1 0 8h-1", // coffee
        "\uf00b": "M17 2a1 1 0 0 1 1 1v4a3 3 0 0 1-.6 1.8l-.6.8A4 4 0 0 0 16 12v8a2 2 0 0 1-2 2h-4a2 2 0 0 1-2-2v-8a4 4 0 0 0-.8-2.4l-.6-.8A3 3 0 0 1 6 7V3a1 1 0 0 1 1-1zM6 6h12M12 13v1", // flashlight
        "\uf083": "M21.73 18l-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3zM12 9v4M11.6 17a.4.4 0 1 0 .8 0 .4.4 0 1 0-.8 0", // warning
        "\uf090": "M12 15V3M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5", // download
        "\uf097": "M21.17 6.81a1 1 0 0 0-3.98-3.98L3.84 16.17a2 2 0 0 0-.5.83l-1.32 4.35a.5.5 0 0 0 .62.62l4.35-1.32a2 2 0 0 0 .83-.5zM15 5l4 4", // edit
        "\uf09a": "M11.53 2.3a.53.53 0 0 1 .95 0l2.31 4.68a2.12 2.12 0 0 0 1.6 1.16l5.16.75a.53.53 0 0 1 .3.9l-3.74 3.64a2.12 2.12 0 0 0-.61 1.88l.88 5.14a.53.53 0 0 1-.77.56l-4.62-2.43a2.12 2.12 0 0 0-1.97 0l-4.62 2.43a.53.53 0 0 1-.77-.56l.88-5.14a2.12 2.12 0 0 0-.61-1.88L2.16 9.8a.53.53 0 0 1 .3-.9l5.16-.76a2.12 2.12 0 0 0 1.6-1.16z", // star
        "\uf0bc": "M10.68 13.31a16 16 0 0 0 3.41 2.6l1.27-1.27a2 2 0 0 1 2.11-.45 12.84 12.84 0 0 0 2.81.7 2 2 0 0 1 1.72 2v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.42 19.42 0 0 1-3.33-2.67m-2.67-3.34a19.79 19.79 0 0 1-3.07-8.63A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72 12.84 12.84 0 0 0 .7 2.81 2 2 0 0 1-.45 2.11L8.09 9.91M22 2L2 22", // callEnd
        "\uf0d3": "M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2", // person
        "\uf0d4": "M13.83 16.57a1 1 0 0 0 1.21-.3l.36-.47A2 2 0 0 1 17 15h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2A18 18 0 0 1 2 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v3a2 2 0 0 1-.8 1.6l-.47.35a1 1 0 0 0-.29 1.23 14 14 0 0 0 6.39 6.39z", // call
        "\uf10d": "M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z", // pin
        "\uf1ce": "M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7", // resize
        "\uf1db": "M20 10c0 4.99-5.54 10.19-7.4 11.8a1 1 0 0 1-1.2 0C9.54 20.19 4 14.99 4 10a8 8 0 0 1 16 0M12 7a3 3 0 1 0 0 6 3 3 0 0 0 0-6z", // location
        "\uf206": "M4 8V6a2 2 0 0 1 2-2h2M16 4h2a2 2 0 0 1 2 2v2M20 16v2a2 2 0 0 1-2 2h-2M8 20H6a2 2 0 0 1-2-2v-2M7 8h10v8H7zM9.5 11h5M9.5 13.5h3.5", // scan
        "\uf2d5": "M8 3h7a2 2 0 0 1 2 2v6M16 21H9a2 2 0 0 1-2-2v-6M3 8l4-4 4 4M7 4v6a2 2 0 0 0 2 2M21 16l-4 4-4-4M17 20v-6a2 2 0 0 0-2-2", // rotate
        "\uf2df": "M12 17H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v2M6 21h6M9 17v4M16.5 9h3.5a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-3.5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2zM17.5 18h1.5", // mirror
        "\uf500": "M12 3L2 8l10 5 10-5-10-5zM2 13l10 5 10-5M2 18l10 5 10-5", // shelf
        "\uf64d": "M15 3h6v6M10 14L21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6", // popOut
        "\uf732": "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM9 7.5h6", // island
        "\uf8c7": "M12 2v10M18.4 6.6a9 9 0 1 1-12.77.04", // power
    })

    readonly property string apps: "\ue5c3" // apps
    readonly property string arrowDown: "\ue5db" // arrow_downward
    readonly property string arrowUp: "\ue5d8" // arrow_upward
    readonly property string attach: "\ue226" // attach_file
    readonly property string back: "\ue5cb" // chevron_left
    readonly property string backspace: "\ue14a" // backspace
    readonly property string battery: "\ue1a5" // battery_full
    readonly property string bell: "\ue7f5" // notifications
    readonly property string bluetooth: "\ue1a7" // bluetooth
    readonly property string bolt: "\uea0b" // bolt
    readonly property string book: "\uea19" // menu_book
    readonly property string brightness: "\ue3ab" // brightness_6
    readonly property string call: "\uf0d4" // call
    readonly property string callEnd: "\uf0bc" // call_end
    readonly property string callIncoming: "\ue0b5" // call_received
    readonly property string callMissed: "\ue0b4" // call_missed
    readonly property string callOutgoing: "\ue0b2" // call_made
    readonly property string camera: "\ue412" // photo_camera
    readonly property string check: "\ue668" // check
    readonly property string checkSquare: "\ue9de" // check_box
    readonly property string chevronDown: "\ue5cf" // expand_more
    readonly property string chevronRight: "\ue5cc" // chevron_right
    readonly property string chevronUp: "\ue5ce" // expand_less
    readonly property string clipboard: "\ue14f" // content_paste
    readonly property string clipboardList: "\ue85d" // assignment
    readonly property string close: "\ue5cd" // close
    readonly property string code: "\ue86f" // code
    readonly property string coffee: "\uefef" // coffee
    readonly property string colorDrop: "\ue798" // water_drop
    readonly property string colorSwatch: "\ue997" // colors
    readonly property string columns: "\uf847" // view_column_2
    readonly property string compass: "\ue87a" // explore
    readonly property string copy: "\ue14d" // content_copy
    readonly property string deck: "\ue871" // dashboard
    readonly property string desktop: "\ue30c" // desktop_windows
    readonly property string dialpad: "\ue0bc" // dialpad
    readonly property string download: "\uf090" // download
    readonly property string edit: "\uf097" // edit
    readonly property string eyeOff: "\ue8f5" // visibility_off
    readonly property string file: "\ue873" // description
    readonly property string flashlight: "\uf00b" // flashlight_on
    readonly property string folder: "\ue2c7" // folder
    readonly property string forward10: "\ue056" // forward_10
    readonly property string gamepad: "\uea28" // sports_esports
    readonly property string glass: "\ue3a5" // blur_on
    readonly property string globe: "\uea07" // language
    readonly property string grip: "\ue945" // drag_indicator
    readonly property string heart: "\ue87e" // favorite
    readonly property string history: "\ue8b3" // history
    readonly property string home: "\ue9b2" // home
    readonly property string info: "\ue88e" // info
    readonly property string island: "\uf732" // top_panel_open
    readonly property string keyboard: "\ue312" // keyboard
    readonly property string laptop: "\ue321" // laptop_windows
    readonly property string listBullets: "\ue241" // format_list_bulleted
    readonly property string location: "\uf1db" // location_on
    readonly property string lock: "\ue899" // lock
    readonly property string archive: "\ue149" // archive
    readonly property string mail: "\ue159" // mail
    readonly property string megaphone: "\uef49" // campaign
    readonly property string messages: "\ue0c9" // chat
    readonly property string mic: "\ue31d" // mic
    readonly property string micOff: "\ue02b" // mic_off
    readonly property string minimize: "\ue931" // minimize
    readonly property string mirror: "\uf2df" // mobile_screen_share
    readonly property string moon: "\ue51c" // dark_mode
    readonly property string more: "\ue5d3" // more_horiz
    readonly property string music: "\ue405" // music_note
    readonly property string openExternal: "\ue89e" // open_in_new
    readonly property string palette: "\ue40a" // palette
    readonly property string pause: "\ue034" // pause
    readonly property string person: "\uf0d3" // person
    readonly property string phone: "\ue7ba" // smartphone
    readonly property string photo: "\ue3f4" // image
    readonly property string pin: "\uf10d" // push_pin
    readonly property string play: "\ue037" // play_arrow
    readonly property string plus: "\ue145" // add
    readonly property string popOut: "\uf64d" // pip
    readonly property string power: "\uf8c7" // power_settings_new
    readonly property string qr: "\uef6b" // qr_code
    readonly property string record: "\ue061" // fiber_manual_record
    readonly property string redo: "\ue15a" // redo
    readonly property string refresh: "\ue5d5" // refresh
    readonly property string resize: "\uf1ce" // open_in_full
    readonly property string rewind10: "\ue059" // replay_10
    readonly property string ring: "\ue7f7" // notifications_active
    readonly property string rotate: "\uf2d5" // screen_rotation
    readonly property string scan: "\uf206" // qr_code_scanner
    readonly property string screenOff: "\ue201" // mobile_off
    readonly property string search: "\uef7a" // search
    readonly property string send: "\ue163" // send
    readonly property string settings: "\ue8b8" // settings
    readonly property string share: "\ue80d" // share
    readonly property string shelf: "\uf500" // stacks
    readonly property string shield: "\ue9e0" // shield
    readonly property string signal: "\ue202" // signal_cellular_alt
    readonly property string skipNext: "\ue044" // skip_next
    readonly property string skipPrevious: "\ue045" // skip_previous
    readonly property string soundOff: "\ue04f" // volume_off
    readonly property string sparkle: "\ue65f" // auto_awesome
    readonly property string speaker: "\ue050" // volume_up
    readonly property string star: "\uf09a" // star
    readonly property string stopSquare: "\ue047" // stop
    readonly property string switchCamera: "\uefeb" // cameraswitch
    readonly property string terminal: "\ueb8e" // terminal
    readonly property string text: "\ue262" // text_fields
    readonly property string toggleOff: "\ue9f5" // toggle_off
    readonly property string toggleOn: "\ue9f6" // toggle_on
    readonly property string trash: "\ue92e" // delete
    readonly property string turnRight: "\ueaab" // rotate_90_degrees_cw
    readonly property string undo: "\ue166" // undo
    readonly property string unlink: "\ue16f" // link_off
    readonly property string usb: "\ue1e0" // usb
    readonly property string video: "\ue04b" // videocam
    readonly property string volumeDown: "\ue04d" // volume_down
    readonly property string volumeUp: "\ue050" // volume_up
    readonly property string warning: "\uf083" // warning
    readonly property string whatsNew: "\uef49" // campaign
    readonly property string wide: "\uf730" // width
    readonly property string wifi: "\ue63e" // wifi
    readonly property string window: "\ue069" // web_asset

    // The NectarLink mark in one colour (desktop/app/src/mark.rs). PathIcon
    // draws `markLarge` from 32 device pixels up: a gap sets the drop apart
    // from the loops where there are enough pixels for it.
    readonly property string mark: "M10.08 9.66L10.41 10.01L10.64 10.43L10.75 10.9L10.74 11.38L10.6 11.84L10.35 12.25L10 12.58L9.58 12.81L9.11 12.92L8.63 12.91L8.17 12.77L7.64 12.54L7.16 12.35L6.71 12.19L6.3 12.07L5.91 11.97L5.56 11.91L5.25 11.87L4.97 11.85L4.73 11.85L4.52 11.87L4.35 11.91L4.21 11.95L4.1 11.99L4.01 12.03L3.95 12.08L3.9 12.13L3.85 12.18L3.81 12.24L3.76 12.32L3.72 12.42L3.68 12.54L3.65 12.69L3.63 12.87L3.62 13.08L3.63 13.31L3.66 13.58L3.71 13.86L3.78 14.17L3.87 14.5L3.99 14.84L4.13 15.21L4.3 15.59L4.48 15.96L4.67 16.31L4.86 16.62L5.05 16.9L5.25 17.16L5.43 17.38L5.62 17.56L5.79 17.72L5.95 17.85L6.1 17.95L6.24 18.02L6.36 18.07L6.46 18.11L6.55 18.12L6.62 18.13L6.69 18.13L6.76 18.12L6.84 18.1L6.93 18.06L7.03 18L7.15 17.92L7.29 17.81L7.44 17.67L7.59 17.48L7.76 17.26L7.94 16.99L8.11 16.68L8.28 16.33L8.46 15.93L8.62 15.49L8.79 15L8.95 14.43L9.14 13.99L9.44 13.62L9.82 13.33L10.27 13.16L10.75 13.1L11.22 13.17L11.66 13.36L12.04 13.66L12.33 14.05L12.5 14.5L12.56 14.98L12.49 15.45L12.3 16.08L12.09 16.71L11.87 17.31L11.63 17.87L11.36 18.4L11.08 18.9L10.78 19.36L10.46 19.79L10.12 20.19L9.75 20.55L9.35 20.87L8.93 21.16L8.49 21.4L8.02 21.58L7.53 21.72L7.04 21.79L6.54 21.81L6.04 21.77L5.56 21.67L5.09 21.53L4.64 21.34L4.21 21.11L3.81 20.84L3.42 20.54L3.06 20.21L2.71 19.85L2.38 19.47L2.06 19.05L1.77 18.61L1.48 18.15L1.22 17.66L0.96 17.15L0.73 16.62L0.53 16.1L0.36 15.59L0.21 15.08L0.1 14.57L0.01 14.07L-0.04 13.57L-0.06 13.08L-0.04 12.59L0.02 12.11L0.12 11.63L0.26 11.17L0.45 10.72L0.69 10.29L0.97 9.88L1.31 9.51L1.68 9.18L2.1 8.89L2.54 8.65L3.01 8.46L3.5 8.32L4 8.23L4.52 8.18L5.04 8.17L5.58 8.2L6.13 8.27L6.69 8.37L7.26 8.51L7.85 8.69L8.45 8.9L9.07 9.14L9.67 9.41ZM14.86 10.01L14.56 10.38L14.18 10.67L13.73 10.84L13.25 10.9L12.78 10.83L12.34 10.64L11.96 10.34L11.67 9.95L11.5 9.5L11.44 9.02L11.51 8.55L11.7 7.92L11.91 7.29L12.13 6.69L12.37 6.13L12.64 5.6L12.92 5.1L13.22 4.64L13.54 4.21L13.88 3.81L14.25 3.45L14.65 3.13L15.07 2.84L15.51 2.6L15.98 2.42L16.47 2.28L16.96 2.21L17.46 2.19L17.96 2.23L18.44 2.33L18.91 2.47L19.36 2.66L19.79 2.89L20.19 3.16L20.58 3.46L20.94 3.79L21.29 4.15L21.62 4.53L21.94 4.95L22.23 5.39L22.52 5.85L22.78 6.34L23.04 6.85L23.27 7.38L23.47 7.9L23.64 8.41L23.79 8.92L23.9 9.43L23.99 9.93L24.04 10.43L24.06 10.92L24.04 11.41L23.98 11.89L23.88 12.37L23.74 12.83L23.55 13.28L23.31 13.71L23.03 14.12L22.69 14.49L22.32 14.82L21.9 15.11L21.46 15.35L20.99 15.54L20.5 15.68L20 15.77L19.48 15.82L18.96 15.83L18.42 15.8L17.87 15.73L17.31 15.63L16.74 15.49L16.15 15.31L15.55 15.1L14.93 14.86L14.33 14.59L13.92 14.34L13.59 13.99L13.36 13.57L13.25 13.1L13.26 12.62L13.4 12.16L13.65 11.75L14 11.42L14.42 11.19L14.89 11.08L15.37 11.09L15.83 11.23L16.36 11.46L16.84 11.65L17.29 11.81L17.7 11.93L18.09 12.03L18.44 12.09L18.75 12.13L19.03 12.15L19.27 12.15L19.48 12.13L19.65 12.09L19.79 12.05L19.9 12.01L19.99 11.97L20.05 11.92L20.1 11.87L20.15 11.82L20.19 11.76L20.24 11.68L20.28 11.58L20.32 11.46L20.35 11.31L20.37 11.13L20.38 10.92L20.37 10.69L20.34 10.42L20.29 10.14L20.22 9.83L20.13 9.5L20.01 9.16L19.87 8.79L19.7 8.41L19.52 8.04L19.33 7.69L19.14 7.38L18.95 7.1L18.75 6.84L18.57 6.62L18.38 6.44L18.21 6.28L18.05 6.15L17.9 6.05L17.76 5.98L17.64 5.93L17.54 5.89L17.45 5.88L17.38 5.87L17.31 5.87L17.24 5.88L17.16 5.9L17.07 5.94L16.97 6L16.85 6.08L16.71 6.19L16.56 6.33L16.41 6.52L16.24 6.74L16.06 7.01L15.89 7.32L15.72 7.67L15.54 8.07L15.38 8.51L15.21 9L15.05 9.57ZM14.46 10.85L14.56 11.1L14.64 11.35L14.69 11.62L14.72 11.88L14.71 12.15L14.69 12.41L14.63 12.67L14.55 12.93L14.45 13.18L14.32 13.41L14.17 13.63L14 13.84L13.81 14.02L13.61 14.19L13.38 14.34L13.15 14.46L12.9 14.56L12.65 14.64L12.38 14.69L12.12 14.72L11.85 14.71L11.59 14.69L11.33 14.63L11.07 14.55L10.82 14.45L10.59 14.32L10.37 14.17L10.16 14L9.98 13.81L9.81 13.61L9.66 13.38L9.54 13.15L9.44 12.9L9.36 12.65L9.31 12.38L9.28 12.12L9.29 11.85L9.31 11.59L9.37 11.33L9.45 11.07L9.55 10.82L9.68 10.59L9.83 10.37L10 10.16L10.19 9.98L10.39 9.81L10.62 9.66L10.85 9.54L11.1 9.44L11.35 9.36L11.62 9.31L11.88 9.28L12.15 9.29L12.41 9.31L12.67 9.37L12.93 9.45L13.18 9.55L13.41 9.68L13.63 9.83L13.84 10L14.02 10.19L14.19 10.39L14.34 10.62Z"
    readonly property string markLarge: "M9.6 9.6L9.37 9.85L9.17 10.12L9 10.41L8.85 10.72L8.74 11.04L8.66 11.37L8.61 11.7L8.6 12.04L8.62 12.38L8.68 12.72L8.66 12.71L8.25 12.59L7.71 12.35L7.23 12.16L6.77 12L6.35 11.87L5.96 11.78L5.59 11.71L5.27 11.67L4.97 11.65L4.71 11.66L4.49 11.68L4.3 11.71L4.14 11.76L4.01 11.81L3.91 11.86L3.83 11.92L3.76 11.98L3.69 12.05L3.64 12.13L3.58 12.23L3.53 12.35L3.49 12.49L3.46 12.66L3.43 12.86L3.43 13.08L3.44 13.33L3.46 13.6L3.51 13.9L3.59 14.22L3.68 14.56L3.8 14.91L3.95 15.29L4.12 15.67L4.31 16.06L4.5 16.41L4.7 16.73L4.89 17.02L5.09 17.28L5.29 17.51L5.48 17.71L5.66 17.87L5.84 18.01L6 18.12L6.15 18.2L6.29 18.26L6.41 18.3L6.52 18.32L6.62 18.33L6.71 18.32L6.81 18.31L6.9 18.28L7.01 18.24L7.14 18.17L7.27 18.08L7.42 17.96L7.58 17.8L7.75 17.61L7.93 17.37L8.1 17.09L8.29 16.77L8.46 16.41L8.64 16L8.81 15.55L8.97 15.06L9.14 14.49L9.31 14.1L9.32 14.09L9.54 14.34L9.78 14.58L10.05 14.78L10.34 14.96L10.64 15.11L10.96 15.23L11.29 15.32L11.62 15.38L11.96 15.4L12.3 15.39L12.29 15.4L12.11 16.03L11.91 16.65L11.69 17.24L11.45 17.79L11.19 18.31L10.91 18.79L10.62 19.25L10.31 19.67L9.97 20.05L9.62 20.4L9.23 20.72L8.83 20.99L8.4 21.22L7.95 21.4L7.49 21.52L7.02 21.6L6.54 21.61L6.07 21.57L5.61 21.48L5.16 21.34L4.73 21.16L4.32 20.94L3.92 20.68L3.55 20.39L3.19 20.07L2.86 19.72L2.53 19.34L2.23 18.94L1.93 18.51L1.66 18.05L1.39 17.57L1.14 17.06L0.92 16.55L0.72 16.04L0.55 15.53L0.4 15.03L0.29 14.53L0.21 14.04L0.16 13.56L0.14 13.08L0.16 12.61L0.21 12.14L0.31 11.68L0.44 11.24L0.63 10.8L0.85 10.39L1.13 10L1.45 9.65L1.81 9.33L2.2 9.06L2.63 8.83L3.08 8.65L3.55 8.52L4.03 8.43L4.53 8.38L5.04 8.37L5.56 8.4L6.1 8.46L6.65 8.57L7.21 8.7L7.79 8.88L8.38 9.08L8.99 9.33L9.59 9.59ZM14.69 9.9L14.68 9.91L14.46 9.66L14.22 9.42L13.95 9.22L13.66 9.04L13.36 8.89L13.04 8.77L12.71 8.68L12.38 8.62L12.04 8.6L11.7 8.61L11.71 8.6L11.89 7.97L12.09 7.35L12.31 6.76L12.55 6.21L12.81 5.69L13.09 5.21L13.38 4.75L13.69 4.33L14.03 3.95L14.38 3.6L14.77 3.28L15.17 3.01L15.6 2.78L16.05 2.6L16.51 2.48L16.98 2.4L17.46 2.39L17.93 2.43L18.39 2.52L18.84 2.66L19.27 2.84L19.68 3.06L20.08 3.32L20.45 3.61L20.81 3.93L21.14 4.28L21.47 4.66L21.77 5.06L22.07 5.49L22.34 5.95L22.61 6.43L22.86 6.94L23.08 7.45L23.28 7.96L23.45 8.47L23.6 8.97L23.71 9.47L23.79 9.96L23.84 10.44L23.86 10.92L23.84 11.39L23.79 11.86L23.69 12.32L23.56 12.76L23.37 13.2L23.15 13.61L22.87 14L22.55 14.35L22.19 14.67L21.8 14.94L21.37 15.17L20.92 15.35L20.45 15.48L19.97 15.57L19.47 15.62L18.96 15.63L18.44 15.6L17.9 15.54L17.35 15.43L16.79 15.3L16.21 15.12L15.62 14.92L15.01 14.67L14.41 14.41L14.4 14.4L14.63 14.15L14.83 13.88L15 13.59L15.15 13.28L15.26 12.96L15.34 12.63L15.39 12.3L15.4 11.96L15.38 11.62L15.32 11.28L15.34 11.29L15.75 11.41L16.29 11.65L16.77 11.84L17.23 12L17.65 12.13L18.04 12.22L18.41 12.29L18.73 12.33L19.03 12.35L19.29 12.34L19.51 12.32L19.7 12.29L19.86 12.24L19.99 12.19L20.09 12.14L20.17 12.08L20.24 12.02L20.31 11.95L20.36 11.87L20.42 11.77L20.47 11.65L20.51 11.51L20.54 11.34L20.57 11.14L20.57 10.92L20.56 10.67L20.54 10.4L20.49 10.1L20.41 9.78L20.32 9.44L20.2 9.09L20.05 8.71L19.88 8.33L19.69 7.94L19.5 7.59L19.3 7.27L19.11 6.98L18.91 6.72L18.71 6.49L18.52 6.29L18.34 6.13L18.16 5.99L18 5.88L17.85 5.8L17.71 5.74L17.59 5.7L17.48 5.68L17.38 5.67L17.29 5.68L17.19 5.69L17.1 5.72L16.99 5.76L16.86 5.83L16.73 5.92L16.58 6.04L16.42 6.2L16.25 6.39L16.07 6.63L15.9 6.91L15.71 7.23L15.54 7.59L15.36 8L15.19 8.45L15.03 8.94L14.86 9.51ZM13.8 11.16L13.87 11.34L13.93 11.53L13.96 11.72L13.98 11.91L13.98 12.11L13.96 12.3L13.92 12.49L13.86 12.68L13.79 12.86L13.69 13.03L13.59 13.19L13.46 13.34L13.32 13.48L13.17 13.6L13.01 13.71L12.84 13.8L12.66 13.87L12.47 13.93L12.28 13.96L12.09 13.98L11.89 13.98L11.7 13.96L11.51 13.92L11.32 13.86L11.14 13.79L10.97 13.69L10.81 13.59L10.66 13.46L10.52 13.32L10.4 13.17L10.29 13.01L10.2 12.84L10.13 12.66L10.07 12.47L10.04 12.28L10.02 12.09L10.02 11.89L10.04 11.7L10.08 11.51L10.14 11.32L10.21 11.14L10.31 10.97L10.41 10.81L10.54 10.66L10.68 10.52L10.83 10.4L10.99 10.29L11.16 10.2L11.34 10.13L11.53 10.07L11.72 10.04L11.91 10.02L12.11 10.02L12.3 10.04L12.49 10.08L12.68 10.14L12.86 10.21L13.03 10.31L13.19 10.41L13.34 10.54L13.48 10.68L13.6 10.83L13.71 10.99Z"
    // Brand marks, from Simple Icons (CC0).
    readonly property string brandDiscord: "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z"
    readonly property string brandGitHub: "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12"
    readonly property string brandX: "M18.901 1.153h3.68l-8.04 9.19L24 22.846h-7.406l-5.8-7.584-6.638 7.584H.474l8.6-9.83L0 1.154h7.594l5.243 6.932ZM17.61 20.644h2.039L6.486 3.24H4.298Z"
}
